use super::*;
use components::*;
impl Painter {
  pub(super) unsafe fn components_view(&self, out: HDC, l: Layout, v: &View, p: &Page) {
    self.copy(out, 0, 0, l.width + 1, STRIP);
    let c = self.colors;
    let slots = Page::slots(l);
    let end = l.height - FOOT;
    let mut y = STRIP;
    while y < end {
      let h = (end - y).min(96);
      self.fill(0, 0, l.width + 1, h + 1, c.base);
      self.fill(10, 0, 190, h + 1, c.panel);
      self.copy(out, 0, y, l.width + 1, h);
      y += h;
    }
    for (i, name) in SECTIONS.iter().enumerate() {
      let active = i == p.section;
      self.fill(10, 0, 190, 43, c.panel);
      if active {
        self.tile([16, 2, 178, 38], 7, c.selected, c.selected);
        self.tile([16, 11, 3, 20], 3, 0x1684ef, 0x1684ef)
      }
      self.text(
        ["\u{e7f4}", "\u{e7f8}", "\u{e90e}", "\u{e7ba}", "\u{e823}"][i],
        [22, 0, 32, 42],
        5,
        if active { 0x1684ef } else { c.muted },
        DT_CENTER,
      );
      self.text(name, [56, 0, 137, 42], 0, c.text, DT_LEFT);
      self.copy(out, 10, 81 + i as i32 * 42, 190, 42);
    }
    let w = l.width;
    self.fill(210, 0, w - 210, 63, c.base);
    self.text(SECTIONS[p.section], [221, 0, 290, 60], 2, c.text, DT_LEFT);
    let hint = if p.section == 4 {
      "Lookout · planned"
    } else if p.rows.is_empty() {
      "No matching settings"
    } else if p.rows.len() > slots {
      &format!(
        "{}–{} of {}    ↑ ↓",
        p.first + 1,
        (p.first + slots).min(p.rows.len()),
        p.rows.len()
      )
    } else {
      "Changes save automatically"
    };
    self.text(hint, [w - 336, 0, 310, 60], 0, c.muted, DT_RIGHT);
    self.copy(out, 210, STRIP, w - 210, 130 - STRIP);
    for (j, r) in p.rows.iter().skip(p.first).take(slots).enumerate() {
      let active = p.focus == j + p.first;
      self.fill(210, 0, w - 210, 55, c.base);
      self.tile(
        [211, 1, w - 224, 51],
        7,
        c.panel,
        if active { 0x1684ef } else { c.line },
      );
      self.text(r.title, [230, 4, w - 484, 23], 0, c.text, DT_LEFT);
      self.text(r.hint, [230, 25, w - 440, 21], 1, c.muted, DT_LEFT);
      let label = r.label(&p.c);
      if (config::HIGH..config::DESK).contains(&r.key) {
        let i = (r.key - config::HIGH) / 2;
        self.text(
          &value(i, p.data[i], true),
          [w - 330, 0, 97, 52],
          0,
          c.muted,
          DT_RIGHT,
        );
      }
      if label == "On" || (label == "Off" && r.choices.is_empty()) {
        let on = label == "On";
        let bg = if on { 0x137adc } else { c.line };
        self.tile([w - 74, 16, 40, 21], 20, bg, bg);
        self.tile(
          [w - if on { 53 } else { 71 }, 19, 15, 15],
          15,
          0xffffff,
          0xffffff,
        )
      } else {
        self.tile([w - 211, 11, 179, 31], 6, c.base, c.line);
        self.text(&label, [w - 208, 11, 152, 31], 0, c.text, DT_CENTER);
        self.text(
          if r.key >= config::COUNT {
            "\u{e76c}"
          } else {
            "\u{e70d}"
          },
          [w - 61, 11, 27, 31],
          5,
          c.muted,
          DT_CENTER,
        )
      }
      self.copy(out, 210, 130 + j as i32 * 54, w - 210, 54);
    }
    self.list_footer(
      out,
      l,
      v,
      if !p.status.is_empty() {
        p.status
      } else if tray().is_null() {
        "Tray offline · settings apply at next tray launch"
      } else if !compatible(tray()) {
        "Older tray running · restart with the matching Win32 release"
      } else {
        "Tray running · ← → sections    ↑ ↓ settings    Enter to change"
      },
      "Components",
    )
  }
}
