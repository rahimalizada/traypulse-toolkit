use super::*;
use crate::{
  services::{LIST, SUMMARY},
  startup::*,
};
impl Painter {
  pub(super) unsafe fn startup_table(&self, out: HDC, l: Layout, v: &View, p: &Page) {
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
      let color = if i == p.sort { c.text } else { c.muted };
      self.text(
        &label,
        [x + 9, 0, w - if i == 3 { 32 } else { 16 }, LIST - STRIP],
        0,
        color,
        DT_LEFT,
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
      let selected = p.visible.get(pos).is_some_and(|&i| Some(i) == p.selected);
      self.fill(
        MARGIN,
        0,
        width - BAR,
        ROW + 1,
        if selected { c.selected } else { c.panel },
      );
      if let Some(s) = s {
        let enabled = matches!(s.state, State::Enabled | State::Managed);
        let muted = blend(c.muted, c.panel, 18);
        let fg = if enabled { c.text } else { muted };
        let x = edges[0] + 8;
        self.text("\u{e737}", [x, 0, 17, ROW], 5, muted, DT_CENTER);
        let badge = if s.missing { 74 } else { 0 };
        self.text(
          &s.name,
          [x + 22, 0, edges[1] - x - 27 - badge, ROW],
          0,
          fg,
          DT_LEFT,
        );
        if s.missing {
          let left = edges[1] - badge;
          self.tile([left, 4, 68, 16], 12, c.panel, 0xd99826);
          self.text("File missing", [left, 3, 68, 18], 1, 0xd88a00, DT_CENTER);
        }
        for i in [1, 3, 4] {
          self.text(
            s.text(i),
            [edges[i] + 9, 0, edges[i + 1] - edges[i] - 14, ROW],
            if i == 4 { 6 } else { 0 },
            muted,
            DT_LEFT,
          );
        }
        let x = edges[2] + 9;
        let tint = if enabled {
          0x137de4
        } else {
          blend(c.panel, c.muted, 46)
        };
        let tint = if s.editable() {
          tint
        } else {
          blend(tint, c.panel, 55)
        };
        self.tile([x, 5, 28, 14], 14, tint, tint);
        self.tile(
          [x + if enabled { 16 } else { 2 }, 7, 10, 10],
          10,
          0xffffff,
          0xffffff,
        );
        self.text(
          s.text(2),
          [x + 34, 0, edges[3] - x - 36, ROW],
          0,
          fg,
          DT_LEFT,
        );
      } else if pos == 0 {
        let message = if p.loading {
          "Loading startup items…"
        } else if p.rows.is_empty() && !p.notice.is_empty() {
          &p.notice
        } else {
          "No matching startup items"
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
      "{} of {} enabled{}",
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
    } else {
      "Disabled items can be enabled again. Changing an all-users startup item requires administrator rights."
    };
    self.text(
      hint,
      [MARGIN + 220, 0, width - 230, SUMMARY],
      0,
      c.muted,
      DT_RIGHT,
    );
    self.copy(out, MARGIN, end, width, SUMMARY);
    self.list_footer(out, l, v, &p.status, "Updates every 10 s");
  }
}
