use super::*;
use components::*;
use settings::{CARD, CARDS, NAV_STEP};
impl Painter {
  pub(super) unsafe fn components_view(&self, l: Layout, v: &View, p: &Page) {
    let c = self.colors;
    self.tools(l, &[PICK, MORE]);
    let (edge, side, w) = settings::Page::bounds(l);
    let x = edge + side + 32;
    let slots = Page::slots(l);
    for (i, name) in SECTIONS.iter().enumerate() {
      self.at(NAV_TOP + i as i32 * NAV_STEP);
      let active = i == p.section;
      if active {
        self.tile([edge, 0, side, NAV_STEP - 3], 10, c.panel, c.line);
        self.mark(edge, 17);
      }
      let color = if active { c.text } else { c.muted };
      self.glyph(
        ["\u{e7f4}", "\u{e7f8}", "\u{e90e}", "\u{e7ba}", "\u{e823}"][i],
        [edge + 8, 0, 26, NAV_STEP - 3],
        color,
      );
      self.text(
        name,
        [edge + 39, 0, side - 44, NAV_STEP - 3],
        BODY,
        color,
        DT_LEFT,
      );
    }
    self.at(STRIP);
    self.text(
      SECTIONS[p.section],
      [x, 4, 290, 32],
      STRONG,
      c.text,
      DT_LEFT,
    );
    let range;
    let hint = if !p.status.is_empty() {
      p.status
    } else if tray().is_null() {
      "Tray offline · settings apply at next tray launch"
    } else if !compatible(tray()) {
      "Older tray running · restart with the matching Win32 release"
    } else if p.section == 4 {
      "Lookout · planned"
    } else if p.rows.is_empty() {
      "No matching settings"
    } else if p.rows.len() > slots {
      range = format!(
        "{}–{} of {}",
        p.first + 1,
        (p.first + slots).min(p.rows.len()),
        p.rows.len()
      );
      &range
    } else {
      "Changes save automatically"
    };
    self.text(hint, [x + w - 420, 4, 420, 32], BODY, c.dim, DT_RIGHT);
    let right = x + w - 17;
    for (j, r) in p.rows.iter().skip(p.first).take(slots).enumerate() {
      self.at(CARDS + j as i32 * CARD);
      let active = p.focus == j + p.first;
      let border = if active { c.accent } else { c.line };
      self.tile([x, 0, w, CARD - 4], 12, c.panel, border);
      self.text(r.title, [x + 17, 12, w - 330, 22], BODY, c.text, DT_LEFT);
      self.text(r.hint, [x + 17, 33, w - 250, 20], SMALL, c.muted, DT_LEFT);
      let label = r.label(&p.c);
      if (config::HIGH..config::DESK).contains(&r.key) {
        let i = (r.key - config::HIGH) / 2;
        self.text(
          &value(i, p.data[i], true),
          [right - 290, 0, 100, CARD - 4],
          BODY,
          c.muted,
          DT_RIGHT,
        );
      }
      if label == "On" || (label == "Off" && r.choices.is_empty()) {
        self.text(
          &label,
          [right - 80, 0, 42, CARD - 4],
          BODY,
          c.muted,
          DT_RIGHT,
        );
        self.switch(right - 30, 25, label == "On", true);
      } else {
        self.picker(&label, [right - 172, 172], r.key >= config::COUNT);
      }
    }
    self.footer(l, v, &services::system_status(), v.cadence(), "");
  }
  /// The dropdown or "open" box at the right of a settings card.
  pub(super) unsafe fn picker(&self, label: &str, [x, w]: [i32; 2], opens: bool) {
    let c = self.colors;
    self.tile([x, 17, w, 32], 9, c.field, c.line);
    self.text(label, [x + 12, 17, w - 42, 32], BODY, c.text, DT_LEFT);
    self.text(
      if opens { NEXT } else { DOWN },
      [x + w - 28, 17, 22, 32],
      TINY,
      c.muted,
      DT_CENTER,
    );
  }
}
