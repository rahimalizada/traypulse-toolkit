use super::*;
use crate::{
  connections::*,
  services::{LIST, SUMMARY},
};
impl Painter {
  pub(super) unsafe fn connection_table(&self, out: HDC, l: Layout, v: &View, p: &Page) {
    let c = self.colors;
    for (i, &(right, glyph, _)) in BUTTONS.iter().enumerate() {
      let x = l.width - right - 13;
      let enabled = p.enabled(i + 1);
      self.tile(
        [x, 38, 26, 25],
        6,
        if [p.grouped, !p.grouped, p.hide, false, false][i] {
          c.selected
        } else if enabled {
          c.panel
        } else {
          c.base
        },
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
        [
          x + 9,
          0,
          w - if i == 2 || i == 7 { 30 } else { 12 },
          LIST - STRIP,
        ],
        0,
        color,
        if matches!(i, 1 | 4 | 6) {
          DT_RIGHT
        } else {
          DT_LEFT
        },
      );
      if i == 2 || i == 7 {
        let filter = if i == 2 { p.protocol } else { p.state };
        self.text(
          if filter == 0 { "\u{e70d}" } else { "\u{e71c}" },
          [edges[i + 1] - 26, 0, 22, LIST - STRIP],
          5,
          if filter == 0 { c.muted } else { 0x1684ef },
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
      self.fill(
        MARGIN,
        0,
        width - BAR,
        ROW + 1,
        if p.selected == Some(pos) {
          c.selected
        } else {
          c.panel
        },
      );
      if let Some(line) = p.visible.get(pos) {
        let r = &p.rows[line.index];
        let x = edges[0] + 8;
        let pad = if line.child || line.count > 1 { 17 } else { 0 };
        if line.count > 1 {
          self.text(
            if line.open { "\u{e70d}" } else { "\u{e76c}" },
            [x - 4, 0, 18, ROW],
            5,
            c.muted,
            DT_CENTER,
          )
        }
        self.app_icon(r.app.icon.as_deref(), x + pad);
        let start = x + pad + 21;
        let name = if line.count > 1 {
          format!("{}  ({})", r.app.label, line.count)
        } else if p.pinned(r) || !p.note(r).is_empty() {
          format!(
            "{}{}  {}",
            if p.pinned(r) { "★ " } else { "" },
            r.app.label,
            p.note(r)
          )
        } else {
          r.app.label.clone()
        };
        self.text(
          &name,
          [
            start,
            0,
            if line.count > 1 {
              width - start - 30
            } else {
              edges[1] - start - 4
            },
            ROW,
          ],
          0,
          c.text,
          DT_LEFT,
        );
        if line.count == 1 {
          for i in 1..8 {
            let x = edges[i] + 7;
            let w = edges[i + 1] - x - 5;
            match i {
              2 => {
                self.text(
                  if r.e.state == 0 { "UDP" } else { "TCP" },
                  [x, 0, 32, ROW],
                  0,
                  c.text,
                  DT_LEFT,
                );
                if r.e.local.is_ipv6() {
                  self.tile([x + 29, 5, 22, 14], 12, c.panel, c.line);
                  self.text("v6", [x + 29, 0, 22, ROW], 1, c.muted, DT_CENTER);
                }
              }
              7 => {
                let tint = match r.e.state {
                  2 => 0x008fbc,
                  5 => 0x10a557,
                  _ => c.muted,
                };
                self.tile([x, 9, 6, 6], 6, tint, tint);
                self.text(&r.text(i), [x + 12, 0, w - 12, ROW], 0, c.text, DT_LEFT);
              }
              _ => self.text(
                &r.text(i),
                [x, 0, w, ROW],
                if i == 1 { 0 } else { 6 },
                if i == 1 || i >= 5 { c.muted } else { c.text },
                if matches!(i, 1 | 4 | 6) {
                  DT_RIGHT
                } else {
                  DT_LEFT
                },
              ),
            }
          }
        }
      } else if pos == 0 {
        let label = if p.loading {
          "Loading connections…"
        } else if p.query.trim().parse::<u16>().is_ok() {
          "No connections match this port or PID"
        } else {
          "No matching connections"
        };
        self.text(
          label,
          [MARGIN + 10, 0, width - 25, ROW],
          0,
          c.muted,
          DT_LEFT,
        )
      }
      self.copy(out, MARGIN, y, width - BAR, ROW.min(end - y));
      pos += 1;
      y += ROW;
    }
    self.fill(MARGIN, 0, width, SUMMARY + 1, c.panel);
    self.fill(MARGIN, 0, width, 1, c.line);
    let [listen, connected, udp] = p.counts;
    let filter = p.protocol != 0 || p.state != 0;
    let summary = format!(
      "Listening {listen} · Established {connected} · UDP {udp}{}",
      if filter { "   Clear filters ×" } else { "" }
    );
    self.text(
      &summary,
      [MARGIN + 9, 0, 355, SUMMARY],
      0,
      if filter { 0x1684ef } else { c.muted },
      DT_LEFT,
    );
    let hint = if !p.notice.is_empty() {
      &p.notice
    } else if p.selection().is_some() && !p.enabled(6) {
      "Close supports established IPv4 TCP connections with a verified non-system owner."
    } else {
      "Double-click a connection to go to its process."
    };
    self.text(
      hint,
      [MARGIN + 360, 0, width - 370, SUMMARY],
      0,
      c.muted,
      DT_RIGHT,
    );
    self.copy(out, MARGIN, end, width, SUMMARY);
    self.list_footer(out, l, v, &p.status, "Updates every 2 s");
  }
}
