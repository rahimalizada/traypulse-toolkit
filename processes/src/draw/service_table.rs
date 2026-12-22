use super::*;
use crate::services::*;
use windows_sys::Win32::System::Services::{SERVICE_RUNNING, SERVICE_STOPPED};
impl Painter {
  pub(super) unsafe fn service_table(&self, l: Layout, v: &View, p: &Page) {
    let c = self.colors;
    let tools = std::array::from_fn::<Tool, 5, _>(|i| {
      let (right, icon, _) = BUTTONS[i];
      (right, icon, false, p.enabled(i + 1))
    });
    self.tools(l, &tools);
    let edges = p.edges(l);
    self.table_card(l);
    for (i, name) in COLUMNS.iter().enumerate() {
      let column = [edges[i], edges[i + 1]];
      let filter = (i == 3).then_some(p.filter != 0);
      let order = (i == p.sort).then_some(p.desc);
      self.column_title(name, column, order, i == 2, filter);
      if p.column == Some(i) {
        self.fill(column[0] + 10, 35, column[1] - column[0] - 20, 2, c.accent);
      }
    }
    let empty = if p.loading {
      "Loading services…"
    } else if p.rows.is_empty() && !p.notice.is_empty() {
      &p.notice
    } else {
      "No matching services"
    };
    for (y, pos) in self.table_rows(l, p.first, p.visible.len(), empty) {
      self.at(y);
      let s = &p.rows[p.visible[pos]];
      if s.name == p.selected {
        self.selected_row(l);
      }
      for i in 0..6 {
        let x = edges[i];
        let w = edges[i + 1] - x;
        if i == 2 {
          self.text(
            &s.pid_text(),
            [x + 6, 0, w - 14, ROW],
            BODY,
            c.dim,
            DT_RIGHT,
          );
          continue;
        }
        let mut pad = 10;
        let color = match i {
          0 => c.text,
          3 => {
            self.dot(
              x + 8,
              15,
              match s.state {
                SERVICE_RUNNING => GREEN,
                SERVICE_STOPPED => c.dim,
                _ => 0xe5a10a,
              },
            );
            pad = 23;
            c.text
          }
          4 if s.startup() == "Disabled" => AMBER,
          4 if s.startup() != "Manual" => c.text,
          _ => c.dim,
        };
        let badge = i == 1 && (s.packaged() || s.protected());
        self.text(
          s.text(i),
          [x + pad, 0, w - pad - if badge { 24 } else { 6 }, ROW],
          BODY,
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
            [edges[i + 1] - 22, 0, 18, ROW],
            TINY,
            c.dim,
            DT_CENTER,
          );
        }
      }
    }
    let status = format!("{} of {} running", p.running, p.visible.len());
    let hint = if !p.notice.is_empty() {
      &p.notice
    } else if p.selection().is_some_and(Service::protected) {
      "Windows launch protection is enabled"
    } else if p.selection().is_some_and(Service::packaged) {
      "Packaged app service · Windows may restrict changes"
    } else {
      "Managing most services requires administrator rights."
    };
    self.table_summary(l, &status, p.filter != 0, hint);
    self.footer(l, v, &p.status, v.cadence(), "");
  }
}

/// The card, titles, rows and summary line that Services, Startup and Connections share.
impl Painter {
  pub(super) unsafe fn table_card(&self, l: Layout) {
    let c = self.colors;
    self.at(STRIP);
    let w = l.width - 2 * MARGIN;
    self.tile([MARGIN, 0, w, l.height - FOOT - STRIP], 14, c.panel, c.line);
    self.fill(MARGIN + 5, LIST - STRIP - 5, w - 10, 1, c.line);
  }
  pub(super) unsafe fn column_title(
    &self,
    name: &str,
    [x, end]: [i32; 2],
    order: Option<bool>,
    right: bool,
    filter: Option<bool>,
  ) {
    let c = self.colors;
    let w = end - x - if filter.is_some() { 40 } else { 18 };
    self.label(name, [x + 10, 0, w, LIST - STRIP - 5], order, right);
    if let Some(on) = filter {
      self.text(
        if on { "\u{e71c}" } else { DOWN },
        [end - 28, 0, 22, LIST - STRIP - 5],
        TINY,
        if on { c.accent } else { c.muted },
        DT_CENTER,
      );
    }
  }
  /// The rows to draw, as (top, index), with drawing limited to the list.
  pub(super) unsafe fn table_rows(
    &self,
    l: Layout,
    first: usize,
    count: usize,
    empty: &str,
  ) -> impl Iterator<Item = (i32, usize)> {
    let end = l.height - FOOT - SUMMARY;
    self.clip([MARGIN + 1, LIST, l.width - 2 * MARGIN - 2, end - LIST]);
    if count == 0 {
      self.at(LIST);
      self.text(
        empty,
        [MARGIN + 14, 0, l.width - 60, ROW],
        BODY,
        self.colors.muted,
        DT_LEFT,
      );
    }
    (LIST..end).step_by(ROW as usize).zip(first..count)
  }
  pub(super) unsafe fn selected_row(&self, l: Layout) {
    let w = l.width - 2 * MARGIN - 2;
    self.fill(MARGIN + 1, 0, w, ROW, self.colors.selected);
    self.mark(MARGIN + 1, ROW / 2);
  }
  pub(super) unsafe fn table_summary(&self, l: Layout, status: &str, filtered: bool, hint: &str) {
    let c = self.colors;
    self.unclip();
    self.at(l.height - FOOT - SUMMARY);
    let w = l.width - 2 * MARGIN;
    self.fill(MARGIN + 1, 0, w - 2, 1, c.line);
    self.text(
      status,
      [MARGIN + 13, 0, 320, SUMMARY],
      BODY,
      c.muted,
      DT_LEFT,
    );
    let start = MARGIN + 13 + self.measure(status);
    if filtered {
      self.text(
        "Clear filter ×",
        [start + 18, 0, 120, SUMMARY],
        BODY,
        c.accent,
        DT_LEFT,
      );
    }
    let left = start + if filtered { 140 } else { 24 };
    self.text(
      hint,
      [left, 0, l.width - MARGIN - 13 - left, SUMMARY],
      BODY,
      c.muted,
      DT_RIGHT,
    );
  }
}
