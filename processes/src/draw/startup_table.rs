use super::*;
use crate::startup::*;
impl Painter {
  pub(super) unsafe fn startup_table(&self, l: Layout, v: &View, p: &Page) {
    let c = self.colors;
    let tools = std::array::from_fn::<Tool, 2, _>(|i| {
      let (right, icon, _) = BUTTONS[i];
      (right, icon, false, p.enabled(i + 1))
    });
    self.tools(l, &tools);
    let edges = p.edges(l);
    self.table_card(l);
    for (i, name) in COLUMNS.iter().enumerate() {
      let filter = (i == 3).then_some(p.filter != 0);
      let order = (i == p.sort).then_some(p.desc);
      self.column_title(name, [edges[i], edges[i + 1]], order, false, filter);
    }
    let empty = if p.loading {
      "Loading startup items…"
    } else if p.rows.is_empty() && !p.notice.is_empty() {
      &p.notice
    } else {
      "No matching startup items"
    };
    for (y, pos) in self.table_rows(l, p.first, p.visible.len(), empty) {
      self.at(y);
      let s = &p.rows[p.visible[pos]];
      if Some(p.visible[pos]) == p.selected {
        self.selected_row(l);
      }
      let enabled = matches!(s.state, State::Enabled | State::Managed);
      let color = if enabled { c.text } else { c.dim };
      let x = edges[0] + 9;
      self.glyph("\u{e737}", [x, 0, 18, ROW], c.dim);
      let badge = if s.missing { 86 } else { 0 };
      self.text(
        &s.name,
        [x + 25, 0, edges[1] - x - 30 - badge, ROW],
        BODY,
        color,
        DT_LEFT,
      );
      if s.missing {
        let left = edges[1] - badge;
        self.tile([left, 6, 78, 18], 18, c.panel, 0xd99826);
        self.text("File missing", [left, 6, 78, 18], SMALL, AMBER, DT_CENTER);
      }
      for i in [1, 3, 4] {
        self.text(
          s.text(i),
          [edges[i] + 10, 0, edges[i + 1] - edges[i] - 15, ROW],
          if i == 4 { CODE } else { BODY },
          c.dim,
          DT_LEFT,
        );
      }
      let x = edges[2] + 10;
      self.switch(x, 7, enabled, s.editable());
      self.text(
        s.text(2),
        [x + 36, 0, edges[3] - x - 38, ROW],
        BODY,
        color,
        DT_LEFT,
      );
    }
    let status = format!("{} of {} enabled", p.running, p.visible.len());
    let hint = if !p.notice.is_empty() {
      &p.notice
    } else {
      "Disabled items can be enabled again. Changing an all-users startup item requires administrator rights."
    };
    self.table_summary(l, &status, p.filter != 0, hint);
    self.footer(l, v, &p.status, "Updates every 10 s", "");
  }
  pub(super) unsafe fn switch(&self, x: i32, y: i32, on: bool, usable: bool) {
    let c = self.colors;
    let tint = if on { c.accent } else { c.dim };
    let tint = if usable {
      tint
    } else {
      blend(tint, c.panel, 50)
    };
    self.tile([x, y, 28, 16], 16, tint, tint);
    let knob = x + if on { 14 } else { 2 };
    self.tile([knob, y + 2, 12, 12], 12, 0xffffff, 0xffffff);
  }
}
