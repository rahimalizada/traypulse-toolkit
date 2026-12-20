use super::*;
use crate::services::*;
use windows_sys::Win32::System::Services::{SERVICE_RUNNING, SERVICE_STOPPED};
impl Painter {
  pub(super) unsafe fn service_table(&self, out: HDC, l: Layout, v: &View, p: &Page) {
    let c = self.colors;
    for (i, &(right, glyph, _)) in BUTTONS.iter().enumerate() {
      let x = l.width - right - 13;
      let enabled = p.enabled(i + 1);
      self.tile(
        [x, 38, 26, 25],
        6,
        if enabled { c.panel } else { c.base },
        c.line,
      );
      self.text(
        glyph,
        [x, 38, 26, 25],
        5,
        if enabled {
          c.text
        } else {
          blend(c.base, c.muted, 55)
        },
        DT_CENTER,
      );
    }
    self.fill(l.width - 79, 42, 1, 17, c.line);
    self.copy(out, 0, 0, l.width + 1, STRIP);
    let edges = p.edges(l);
    let width = l.width - MARGIN * 2;
    self.fill(MARGIN, 0, width, LIST - STRIP + 1, c.panel);
    for (i, name) in COLUMNS.iter().enumerate() {
      let label = if i == p.sort {
        format!("{name} {}", if p.desc { "↓" } else { "↑" })
      } else {
        (*name).into()
      };
      let x = edges[i];
      let w = edges[i + 1] - x;
      let color = if p.column == Some(i) {
        0x1684ef
      } else if i == p.sort {
        c.text
      } else {
        c.muted
      };
      self.text(
        &label,
        [x + 9, 0, w - if i == 3 { 32 } else { 16 }, LIST - STRIP],
        0,
        color,
        if i == 2 { DT_RIGHT } else { DT_LEFT },
      );
      if i == 3 {
        self.text(
          if p.filter == 0 {
            "\u{e70d}"
          } else {
            "\u{e71c}"
          },
          [edges[4] - 26, 0, 22, LIST - STRIP],
          5,
          if p.filter == 0 { c.muted } else { 0x1684ef },
          DT_CENTER,
        );
      }
    }
    self.fill(MARGIN, LIST - STRIP - 1, width, 1, c.line);
    self.copy(out, MARGIN, STRIP, width, LIST - STRIP);
    let end = l.height - FOOT - SUMMARY;
    let mut y = LIST;
    let mut pos = p.first;
    while y < end {
      let s = p.visible.get(pos).map(|&n| &p.rows[n]);
      let selected = s.is_some_and(|r| r.name == p.selected);
      self.fill(
        MARGIN,
        0,
        width - BAR,
        ROW + 1,
        if selected { c.selected } else { c.panel },
      );
      if let Some(s) = s {
        let secondary = blend(c.muted, c.panel, 24);
        for i in 0..6 {
          let x = edges[i];
          let w = edges[i + 1] - x;
          if i == 2 {
            self.text(
              &s.pid_text(),
              [x + 6, 0, w - 14, ROW],
              0,
              secondary,
              DT_RIGHT,
            );
            continue;
          }
          let mut pad = 9;
          let color = match i {
            0 => c.text,
            3 => {
              let color = match s.state {
                SERVICE_RUNNING => 0x16a35c,
                SERVICE_STOPPED => secondary,
                _ => 0xe5a10a,
              };
              self.tile([x + 7, 9, 6, 6], 6, color, color);
              pad = 19;
              c.text
            }
            4 if s.startup() == "Disabled" => 0xd78300,
            4 if s.startup() != "Manual" => c.text,
            _ => secondary,
          };
          let badge = i == 1 && (s.packaged() || s.protected());
          self.text(
            s.text(i),
            [x + pad, 0, w - pad - if badge { 21 } else { 6 }, ROW],
            0,
            color,
            DT_LEFT,
          );
          if badge {
            self.text(
              if s.protected() {
                "\u{e72e}"
              } else {
                "\u{e7b8}"
              },
              [edges[i + 1] - 20, 0, 18, ROW],
              5,
              c.muted,
              DT_CENTER,
            );
          }
        }
      } else if pos == 0 {
        let message = if p.loading {
          "Loading services…"
        } else if p.rows.is_empty() && !p.notice.is_empty() {
          &p.notice
        } else {
          "No matching services"
        };
        self.text(
          message,
          [MARGIN + 10, 0, width - 25, ROW],
          0,
          c.muted,
          DT_LEFT,
        );
      }
      self.copy(out, MARGIN, y, width - BAR, ROW.min(end - y));
      pos += 1;
      y += ROW;
    }
    self.fill(MARGIN, 0, width, SUMMARY + 1, c.panel);
    self.fill(MARGIN, 0, width, 1, c.line);
    let status = format!(
      "{} of {} running{}",
      p.running,
      p.visible.len(),
      if p.filter == 0 {
        ""
      } else {
        "    Clear filter ×"
      }
    );
    self.text(
      &status,
      [MARGIN + 9, 0, 213, SUMMARY],
      0,
      if p.filter == 0 { c.muted } else { 0x1684ef },
      DT_LEFT,
    );
    let hint = if !p.notice.is_empty() {
      &p.notice
    } else if p.selection().is_some_and(Service::protected) {
      "Windows launch protection is enabled"
    } else if p.selection().is_some_and(Service::packaged) {
      "Packaged app service · Windows may restrict changes"
    } else {
      "Managing most services requires administrator rights."
    };
    self.text(
      hint,
      [MARGIN + 220, 0, width - 230, SUMMARY],
      0,
      c.muted,
      DT_RIGHT,
    );
    self.copy(out, MARGIN, end, width, SUMMARY);
    self.list_footer(out, l, v, &p.status, v.cadence());
  }
  pub(super) unsafe fn list_footer(
    &self,
    out: HDC,
    l: Layout,
    v: &View,
    status: &str,
    cadence: &str,
  ) {
    let c = self.colors;
    self.fill(0, 0, l.width + 1, FOOT + 1, c.base);
    self.tile([MARGIN, 4, 52, 16], 14, c.base, c.line);
    self.text(
      concat!("v", env!("CARGO_PKG_VERSION")),
      [MARGIN, 3, 52, 18],
      1,
      c.muted,
      DT_CENTER,
    );
    self.text(status, [77, 0, l.width - 380, FOOT], 1, c.muted, DT_LEFT);
    self.text(
      if v.browser.paused {
        "Paused · Space to resume"
      } else {
        cadence
      },
      [l.width - 290, 0, 162, FOOT],
      1,
      c.muted,
      DT_RIGHT,
    );
    self.tile([l.width - 114, 4, 103, 16], 14, c.base, c.line);
    self.text(
      v.access(),
      [l.width - 114, 0, 103, FOOT],
      1,
      c.muted,
      DT_CENTER,
    );
    self.copy(out, 0, l.height - FOOT, l.width + 1, FOOT);
  }
}
