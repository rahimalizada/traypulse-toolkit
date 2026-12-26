use super::*;
use settings::{Page, CARD, FIRST, NAV, NAV_STEP, SECTIONS};
use windows_sys::Win32::UI::Controls::{DRAWITEMSTRUCT, ODS_FOCUS, ODS_SELECTED};
impl Painter {
  pub(crate) unsafe fn preference_button(&self, item: &DRAWITEMSTRUCT, l: Layout, p: &Page) {
    if self.begin(item.rcItem.right, item.rcItem.bottom, 0) {
      self.fill(0, 0, l.width, CARD + 1, self.colors.base);
      self.preference(item, l, p);
      self.end(item.hDC);
    }
  }
  unsafe fn preference(&self, item: &DRAWITEMSTRUCT, l: Layout, p: &Page) {
    let c = self.colors;
    let id = item.CtlID as usize;
    let (_, side, width) = Page::bounds(l);
    let focus = item.itemState & (ODS_FOCUS | ODS_SELECTED) != 0;
    let icon = [
      "\u{e771}", "\u{e7e8}", "\u{e765}", "\u{ea18}", "\u{e916}", "\u{e81c}", "\u{e977}",
      "\u{e945}", "\u{e896}", "\u{e8b5}",
    ];
    let border = if focus { c.accent } else { c.line };
    if id < FIRST {
      let i = id - NAV;
      if i >= SECTIONS {
        return;
      }
      let h = NAV_STEP - 3;
      let selected = p.keys.get(p.first).is_some_and(|v| v.0 == i);
      if selected || focus {
        self.tile([0, 0, side, h], 10, c.panel, border)
      }
      if selected {
        self.mark(0, h / 2)
      }
      let color = if selected { c.text } else { c.muted };
      self.glyph(icon[i], [8, 0, 26, h], color);
      let left = 39;
      self.text(
        settings::SECTION_NAMES[i],
        [left, 0, side - 44, h],
        BODY,
        color,
        DT_LEFT,
      );
      return;
    }
    let Some(&(section, k)) = p.keys.get(p.first + id - FIRST) else {
      return;
    };
    self.tile([0, 0, width, CARD - 4], 12, c.panel, border);
    let icon = match k {
      1 => "\u{e793}",
      2 => "\u{e8a1}",
      3 => "\u{e8a3}",
      4 | 5 => "\u{e8d2}",
      6 => "\u{e943}",
      7 => "\u{e9d9}",
      8 => "\u{ed1a}",
      9 => "\u{e790}",
      _ => icon[section],
    };
    let x = 11;
    self.glyph(icon, [x, 0, 32, CARD - 4], c.text);
    let reset = (3..=6).contains(&k);
    let control = match k {
      _ if reset => 250,
      1 => 260,
      2 => 130,
      _ => 172,
    };
    let start = 52;
    let space = width - control - 90;
    let h = p.hint(k);
    let (top, height) = if h.is_empty() {
      (0, CARD - 4)
    } else {
      (12, 22)
    };
    self.text(
      p.title(k),
      [start, top, space, height],
      BODY,
      c.text,
      DT_LEFT,
    );
    self.text(h, [start, 33, space, 20], SMALL, c.muted, DT_LEFT);
    let x = width - control - 17;
    let mut control = control;
    if reset {
      let left = x + control - 60;
      self.tile([left, 17, 60, 32], 9, c.field, c.line);
      self.text("Reset", [left, 17, 60, 32], BODY, c.text, DT_CENTER);
      control -= 68;
    }
    if k == 1 || k == 2 {
      let options = settings::options(k);
      let w = (control - 2) / options.len() as i32;
      let items = options.iter().map(|s| (w, *s)).collect::<Vec<_>>();
      self.segments([x, 17, 32], &items, settings::pref(k), BODY);
    } else {
      self.picker(&p.value(k), [x, control], k >= 26);
    }
  }
  pub(super) unsafe fn options_view(&self, l: Layout, v: &View, p: &Page) {
    let c = self.colors;
    self.tools(l, &[PICK, MORE]);
    let (edge, side, width) = Page::bounds(l);
    let x = edge;
    self.at(STRIP);
    self.tile([x, 4, side, 32], 9, c.field, c.line);
    self.glyph("\u{e721}", [x + 2, 4, 32, 32], c.muted);
    if p.query.is_empty() {
      self.text(
        "Search settings",
        [x + 34, 4, side - 42, 32],
        BODY,
        c.dim,
        DT_LEFT,
      )
    }
    let [bx, by, bw, bh] = Page::reset(l);
    self.tile([bx, by - STRIP, bw, bh], 9, c.field, c.line);
    self.text(
      "Reset settings",
      [bx, by - STRIP, bw, bh],
      BODY,
      c.text,
      DT_CENTER,
    );
    let x = edge + side + 32;
    self.text(
      p.keys
        .get(p.first)
        .map_or("No matching settings", |v| settings::SECTION_NAMES[v.0]),
      [x, 4, width - 128, 32],
      STRONG,
      c.text,
      DT_LEFT,
    );
    let status = services::system_status();
    self.footer(
      l,
      v,
      if p.status.is_empty() {
        &status
      } else {
        p.status
      },
      v.cadence(),
      "",
    )
  }
}
