use super::*;
use crate::connections::*;
impl Painter {
  pub(super) unsafe fn connection_table(&self, l: Layout, v: &View, p: &Page) {
    let c = self.colors;
    let modes = [(33, BUTTONS[0].1), (33, BUTTONS[1].1)];
    self.segments(
      [l.width - 219, 48, 32],
      &modes,
      usize::from(!p.grouped),
      ICON,
    );
    let tools = std::array::from_fn::<Tool, 3, _>(|i| {
      let (right, icon, _) = BUTTONS[i + 2];
      (right, icon, i == 0 && p.hide, p.enabled(i + 3))
    });
    self.tools(l, &tools);
    let edges = p.edges(l);
    self.table_card(l);
    for (i, name) in COLUMNS.iter().enumerate() {
      let filter = match i {
        2 => Some(p.protocol != 0),
        7 => Some(p.state != 0),
        _ => None,
      };
      let order = (i == p.sort).then_some(p.desc);
      let right = matches!(i, 1 | 4 | 6);
      self.column_title(name, [edges[i], edges[i + 1]], order, right, filter);
    }
    let empty = if p.loading {
      "Loading connections…"
    } else if p.query.trim().parse::<u16>().is_ok() {
      "No connections match this port or PID"
    } else {
      "No matching connections"
    };
    for (y, pos) in self.table_rows(l, p.first, p.visible.len(), empty) {
      self.at(y);
      if p.selected == Some(pos) {
        self.selected_row(l);
      }
      let line = &p.visible[pos];
      let r = &p.rows[line.index];
      let x = edges[0] + 9;
      let pad = if line.child || line.count > 1 { 19 } else { 0 };
      if line.count > 1 {
        self.arrow(line.open, x - 2);
      }
      self.app_icon(r.app.icon.as_deref(), x + pad);
      let start = x + pad + 25;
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
      let end = if line.count > 1 {
        l.width - 50
      } else {
        edges[1] - 4
      };
      self.text(&name, [start, 0, end - start, ROW], BODY, c.text, DT_LEFT);
      if line.count > 1 {
        continue;
      }
      for i in 1..8 {
        let x = edges[i] + 9;
        let w = edges[i + 1] - x - 8;
        match i {
          2 => {
            self.text(
              if r.e.state == 0 { "UDP" } else { "TCP" },
              [x, 0, 32, ROW],
              BODY,
              c.text,
              DT_LEFT,
            );
            if r.e.local.is_ipv6() {
              self.tile([x + 31, 6, 25, 18], 18, c.panel, c.line);
              self.text("v6", [x + 31, 6, 25, 18], SMALL, c.muted, DT_CENTER);
            }
          }
          7 => {
            self.dot(
              x,
              15,
              match r.e.state {
                2 => performance::CPU,
                5 => GREEN,
                _ => c.dim,
              },
            );
            self.text(&r.text(i), [x + 15, 0, w - 15, ROW], BODY, c.text, DT_LEFT);
          }
          _ => self.text(
            &r.text(i),
            [x, 0, w, ROW],
            if i == 1 { BODY } else { CODE },
            if i == 1 || i >= 5 { c.dim } else { c.text },
            if matches!(i, 1 | 4 | 6) {
              DT_RIGHT
            } else {
              DT_LEFT
            },
          ),
        }
      }
    }
    let [listen, connected, udp] = p.counts;
    let status = format!("Listening {listen} · Established {connected} · UDP {udp}");
    let hint = if !p.notice.is_empty() {
      &p.notice
    } else if p.selection().is_some() && !p.enabled(6) {
      "Close supports established IPv4 TCP connections with a verified non-system owner."
    } else {
      "Double-click a connection to go to its process."
    };
    self.table_summary(l, &status, p.protocol != 0 || p.state != 0, hint);
    self.footer(
      l,
      v,
      &p.status,
      [
        "Updates every 1 s",
        "Updates every 2 s",
        "Updates every 5 s",
        "Updates every 500 ms",
      ][settings::pref(preferences::CONNECTION)],
      "",
    );
  }
}
