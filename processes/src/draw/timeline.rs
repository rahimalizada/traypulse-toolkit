use super::*;
use crate::history::{controls::*, *};
fn tint(name: &str) -> u32 {
  NAMES.iter().position(|n| *n == name).map_or(0x1684ee, |i| {
    [
      0x009acb, 0x7964df, 0xd38a12, 0x13a262, 0xe54186, 0x729800, 0x1684ee, 0x1684ee, 0x1684ee,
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
impl Painter {
  unsafe fn timeline_plot(&self, out: HDC, l: Layout, p: &Page, band: (usize, i32, i32)) {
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
      series.push((n, 0xeb5a24))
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
    let chart = h - 28;
    let span = (d.end - d.start).max(1);
    let step = (span / 1100 + 1).max(1);
    for off in (0..h).step_by(118) {
      let height = (h - off).min(118);
      self.fill(MARGIN, 0, l.width - 2 * MARGIN, 120, c.panel);
      let b = 28 - off;
      if off == 0 {
        self.text("⠿", [MARGIN + 5, 0, 20, 26], 0, c.muted, DT_CENTER);
        self.tile([LEFT, 11, 7, 7], 3, base, base);
        self.text(
          &format!("{}  ⌄", name.split(" [").next().unwrap_or(name)),
          [LEFT + 13, 0, 150, 27],
          0,
          c.text,
          DT_LEFT,
        );
        self.text(
          &value(current.map_or(NA, |f| f.get(name)), unit(name)),
          [220, 0, 70, 27],
          0,
          c.text,
          DT_LEFT,
        );
        if let Some(key) = &lane.overlay {
          self.tile([293, 3, 245, 21], 18, c.panel, 0xe79469);
          self.text(
            &format!(
              "{}   {}   ×",
              key,
              current.map_or("—".into(), |f| value(f.get(key), unit(key)))
            ),
            [301, 0, 225, 27],
            1,
            0xd96a37,
            DT_LEFT,
          )
        } else {
          self.text("+ Overlay", [295, 0, 100, 27], 1, c.muted, DT_LEFT)
        }
        if marker > 0 {
          self.text(
            &stamp(marker, true),
            [l.width - 280, 0, 230, 27],
            1,
            c.muted,
            DT_RIGHT,
          )
        }
        if p.lanes.len() > 1 {
          self.text("×", [l.width - 43, 0, 30, 26], 2, c.muted, DT_CENTER)
        }
      }
      if p.q.to > p.q.from {
        let x = p.x(l, p.q.from);
        self.fill(x, b, p.x(l, p.q.to) - x, chart, c.selected)
      }
      for j in 0..=4 {
        let y = b + j * (chart - 2) / 4;
        self.fill(LEFT, y, right - LEFT, 1, blend(c.panel, c.line, 60));
        self.text(
          &value(maxima[0] * (4 - j) as f32 / 4., unit(name)),
          [MARGIN, y - 8, LEFT - MARGIN - 4, 15],
          1,
          c.muted,
          DT_RIGHT,
        );
        if let Some(n) = &lane.overlay {
          self.text(
            &value(maxima[1] * (4 - j) as f32 / 4., unit(n)),
            [right + 4, y - 8, LEFT - 14, 15],
            1,
            0xd96a37,
            DT_LEFT,
          )
        }
      }
      for j in 0..=10 {
        self.fill(
          LEFT + (right - LEFT) * j / 10,
          b,
          1,
          chart,
          blend(c.panel, c.line, 50),
        )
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
            if f.flags & GAP == 0 && f.at - t <= step * 2 + f.seconds as i64 + 1 {
              if s == 0 {
                self.fill(
                  px + 1,
                  py + 2,
                  (x - px - 1).max(0),
                  (b + chart - py - 2).max(0),
                  blend(c.panel, color, 11),
                )
              }
              if n != "Process curve" || x % 6 < 4 {
                self.fill(px, py, (x - px).max(1), 2, color);
                self.fill(x, y.min(py), 1, (y - py).abs() + 1, color);
              }
            } else if s == 0 {
              for gap in (px..x).step_by(8) {
                self.fill(gap, b, 1, chart, c.line)
              }
            }
          }
          if s == 0 && p.peaks {
            if let Some(field) = field {
              let peak = f.peaks[field];
              if peak > v {
                let py = y_for(peak);
                self.fill(x, py, 1, y - py, blend(c.panel, color, 62))
              }
            }
          }
          self.fill(x - 1, y, 2, 2, color);
          prev = Some((x, y, f.at));
        }
      }
      if marker > 0 {
        self.fill(p.x(l, marker), b, 1, chart, 0x1482eb)
      }
      if off <= h / 2 && h / 2 < off + height && !d.points.iter().any(|f| f.get(name).is_finite()) {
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
        self.tile(
          [l.width / 2 - 196, h / 2 - off - 1, 392, 29],
          9,
          c.panel,
          c.line,
        );
        self.text(
          label,
          [l.width / 2 - 191, h / 2 - off, 382, 26],
          0,
          c.muted,
          DT_CENTER,
        );
      }
      self.copy(out, MARGIN, top + off, l.width - 2 * MARGIN, height)
    }
  }
  pub(super) unsafe fn timeline(&self, out: HDC, l: Layout, v: &View, p: &Page) {
    let c = self.colors;
    let d = &p.result.data;
    let w = l.width;
    let table = p.table(l);
    for (x, width, label, active) in [
      (
        376,
        62,
        if p.q.end == 0 { "● Live" } else { "Paused" },
        p.q.end == 0,
      ),
      (308, 96, "System history", !p.q.watch),
      (211, 128, "Process observation", p.q.watch),
      (73, 28, "◎", false),
      (41, 28, "•••", false),
    ] {
      self.tile(
        [w - x, 38, width, 25],
        6,
        if active { c.panel } else { c.base },
        c.line,
      );
      self.text(
        label,
        [w - x, 38, width, 25],
        0,
        if x == 376 && active {
          0x149e58
        } else if active {
          c.text
        } else {
          c.muted
        },
        DT_CENTER,
      )
    }
    self.copy(out, 0, 0, w + 1, STRIP);
    self.fill(0, 0, w + 1, 33, c.base);
    let pw = pill_width(l);
    for (i, n) in ["CPU", "Memory", "Disk", "Network", "GPU", "Battery"]
      .iter()
      .enumerate()
    {
      let x = MARGIN + i as i32 * pw;
      let color = tint(NAMES[i]);
      if p.lanes[p.lane].name == NAMES[i] {
        let bg = blend(c.panel, color, 15);
        self.tile([x, 1, pw - 5, 25], 8, bg, bg)
      }
      self.tile([x + 7, 10, 7, 7], 3, color, color);
      self.text(n, [x + 19, 0, 57, 27], 0, c.text, DT_LEFT);
      if pw > 119 {
        self.text(
          &value(p.current().map_or(NA, |f| f.core[i]), UNITS[i]),
          [x + 65, 0, pw - 86, 27],
          1,
          c.text,
          DT_RIGHT,
        )
      }
      self.text("+", [x + pw - 20, 0, 13, 27], 1, c.muted, DT_CENTER)
    }
    self.text(
      "More readings  ⌄",
      [w - 183, 0, 105, 27],
      0,
      c.muted,
      DT_CENTER,
    );
    self.text("+ Lane", [w - 77, 0, 65, 27], 0, c.muted, DT_CENTER);
    self.copy(out, 0, STRIP, w + 1, 32);
    for band in p.bands(l) {
      self.timeline_plot(out, l, p, band)
    }
    self.fill(0, 0, w + 1, 60, c.base);
    self.fill(MARGIN, 0, w - 2 * MARGIN, 48, c.panel);
    let span = d.end - d.start;
    for j in 0..=6 {
      let t = d.start + span * j / 6;
      let label = stamp(t, span >= 86400);
      let text = if span >= 86400 {
        label.get(5..16).unwrap_or(&label)
      } else {
        &label
      };
      self.text(
        text,
        [LEFT - 42 + (w - 2 * LEFT) * j as i32 / 6, 0, 84, 16],
        1,
        c.muted,
        DT_CENTER,
      )
    }
    self.tile([19, 19, 100, 23], 18, c.panel, c.line);
    self.text(
      &format!(
        "{}  ⌄",
        SPANS
          .iter()
          .find(|s| s.0 == p.q.span)
          .map_or("Custom", |s| s.1)
      ),
      [19, 19, 100, 23],
      0,
      c.text,
      DT_CENTER,
    );
    let start = d.earliest.min(d.start);
    let full = (now().max(d.end) - start).max(1);
    let pos = |at: i64| 130 + ((at - start) * (w - 195) as i64 / full) as i32;
    self.tile([130, 20, w - 195, 21], 8, c.panel, c.line);
    self.tile(
      [pos(d.start), 20, (pos(d.end) - pos(d.start)).max(3), 21],
      5,
      c.selected,
      0x1684ef,
    );
    for f in &d.points {
      if f.core[0].is_finite() {
        self.fill(pos(f.at), 38 - (f.core[0] * 0.15) as i32, 2, 2, 0x179fda)
      }
    }
    self.text("Now", [w - 62, 17, 49, 25], 1, c.muted, DT_CENTER);
    self.tile([w / 2 - 17, 52, 34, 3], 3, c.line, c.line);
    self.copy(out, 0, table - 58, w + 1, 58);
    self.fill(MARGIN, 0, w - 2 * MARGIN, 58, c.panel);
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
      self.text(&txt, [20, 0, w - 240, 34], 0, c.text, DT_LEFT);
      self.text(
        if watch.on {
          "Stop observation"
        } else {
          "Resume"
        },
        [w - 203, 0, 110, 34],
        0,
        c.text,
        DT_CENTER,
      );
      self.text("Delete…", [w - 92, 0, 76, 34], 0, 0xde5346, DT_CENTER);
    } else {
      self.text(
        if p.q.to > 0 {
          "Selected time   ×"
        } else if p.q.end > 0 {
          "Paused processes"
        } else {
          "Latest processes"
        },
        [22, 0, 125, 34],
        2,
        c.text,
        DT_LEFT,
      );
      for (i, n) in ["Moment", "Range"].iter().enumerate() {
        let x = 150 + i as i32 * 80;
        self.tile(
          [x, 5, 78, 24],
          6,
          if p.q.range == (i == 1) {
            c.selected
          } else {
            c.panel
          },
          c.line,
        );
        self.text(n, [x, 5, 78, 24], 0, c.text, DT_CENTER)
      }
      if p.q.to > p.q.from {
        self.text("Zoom to selection", [320, 0, 117, 34], 0, 0x1684ef, DT_LEFT)
      }
      self.tile([w - 282, 5, 163, 24], 6, c.panel, c.line);
      self.text(
        if p.search.is_empty() {
          "Search processes"
        } else {
          &p.search
        },
        [w - 273, 5, 148, 24],
        0,
        c.muted,
        DT_LEFT,
      );
      self.tile([w - 109, 5, 91, 24], 6, c.panel, c.line);
      self.text("▥  Columns", [w - 109, 5, 91, 24], 0, c.text, DT_CENTER);
    }
    let nw = name_width(p, l);
    let fields = p.fields();
    self.text("Name", [39, 34, nw - 40, 22], 0, c.muted, DT_LEFT);
    self.text(
      if p.q.watch { "Run" } else { "Trend" },
      [nw, 34, 103, 22],
      0,
      c.muted,
      DT_RIGHT,
    );
    let mut x = nw + 115;
    for &i in &fields {
      let width = field_width(i);
      if x + width > w {
        break;
      }
      let name = if p.sort == i {
        format!("{} {}", label(i), if p.desc { "↓" } else { "↑" })
      } else {
        label(i).into()
      };
      self.text(&name, [x, 34, width - 7, 22], 1, c.muted, DT_RIGHT);
      x += width;
    }
    self.fill(MARGIN, 56, w - 2 * MARGIN, 1, c.line);
    self.copy(out, MARGIN, table, w - 2 * MARGIN, 57);
    let mut y = table + 57;
    let mut pos = p.first;
    while y < l.height - FOOT - 26 {
      self.fill(MARGIN, 0, w - 2 * MARGIN, ROW + 1, c.panel);
      if let Some(&i) = p.visible.get(pos) {
        let r = &d.rows[i];
        let task = &r.task;
        if Some(task.key) == p.selected || p.q.watch && p.q.run == Some(task.key) {
          self.fill(MARGIN, 0, w - 2 * MARGIN, ROW, c.selected)
        }
        let mut title = format!("{}    PID {}", task.name, task.key.0);
        if let Some(group) = p
          .groups
          .get(&task.name)
          .filter(|g| g.len() > 1 && g[0] == i)
        {
          let expanded = p.expand.contains(&task.name) || !p.search.is_empty();
          self.text(
            if expanded { "⌄" } else { "›" },
            [14, 0, 21, ROW],
            2,
            c.muted,
            DT_CENTER,
          );
          if !expanded {
            title = format!("{}    ×{}", task.name, group.len())
          }
        }
        self.text(&title, [39, 0, nw - 46, ROW], 0, c.text, DT_LEFT);
        let max = r.trend.iter().copied().fold(1., f32::max);
        for (j, v) in r.trend.iter().enumerate() {
          if v.is_finite() {
            let high = (v / max * 15.) as i32;
            self.fill(
              nw + j as i32 * 3,
              19 - high,
              3,
              high,
              blend(c.panel, 0x159bcb, 20),
            );
            self.fill(nw + j as i32 * 3, 18 - high, 3, 1, 0x159bcb)
          }
        }
        let mut x = nw + 115;
        for &i in &fields {
          let width = field_width(i);
          if x + width > w {
            break;
          }
          if i < 6 && r.number(i) > 0. {
            let strength = (r.number(i) / [40., 1e9, 1e7, 1e7, 60., 60.][i]).min(1.);
            self.fill(
              x,
              0,
              width - 1,
              ROW - 1,
              blend(c.panel, 0xe9aa42, (strength * 41.) as u32 + 4),
            )
          }
          self.text(
            &p.cell(r, i),
            [x, 0, width - 7, ROW],
            0,
            if i == 5 { c.muted } else { c.text },
            DT_RIGHT,
          );
          x += width
        }
      } else if pos == 0 {
        self.text(
          if p.search.is_empty() {
            "No processes recorded for this period"
          } else {
            "No matching processes"
          },
          [23, 0, w - 55, ROW],
          0,
          c.muted,
          DT_LEFT,
        )
      }
      self.copy(
        out,
        MARGIN,
        y,
        w - 2 * MARGIN,
        ROW.min(l.height - FOOT - 26 - y),
      );
      pos += 1;
      y += ROW;
    }
    self.fill(0, 0, w + 1, 27, c.panel);
    self.fill(0, 0, w, 1, c.line);
    let status = format!(
      "{}   ·   {}   ·   {}",
      if p.result.recording {
        "● Recording"
      } else {
        "Recording off"
      },
      bytes(p.result.size as f64),
      if d.points.is_empty() {
        "No records".to_string()
      } else {
        format!("Earliest {}", stamp(d.earliest, true))
      }
    );
    self.text(
      &status,
      [20, 0, 386, 26],
      1,
      if p.result.recording {
        0x149e58
      } else {
        c.muted
      },
      DT_LEFT,
    );
    let hint = if !p.notice.is_empty() {
      p.notice.clone()
    } else if !p.result.message.is_empty() {
      p.result.message.clone()
    } else if d.bad {
      "Damaged or unavailable frames · Some data omitted".into()
    } else if (p.hover.is_some() || p.q.to != 0) && p.current().is_none() {
      "No recording at this time".into()
    } else if p.q.watch && p.result.watch.on && !d.rows.iter().any(|r| d.end - r.last <= 5) {
      "Waiting for the observed program to run".into()
    } else if d.gaps > 0 || d.partial {
      format!(
        "Gaps: {} · Incomplete recording · {} seconds covered",
        d.gaps, d.covered
      )
    } else {
      "5-second frames   ·   Recent samples at 1 second   ·   Recording settings  •••".into()
    };
    self.text(&hint, [410, 0, w - 431, 26], 1, c.muted, DT_RIGHT);
    self.copy(out, 0, l.height - FOOT - 26, w + 1, 26);
    self.list_footer(out, l, v, &p.result.status, "History · 1 s")
  }
}
