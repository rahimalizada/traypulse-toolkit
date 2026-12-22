use super::*;
use settings::{accent, hint, rtl, title, tr, Page, FIRST, NAV};
use windows_sys::Win32::UI::Controls::{DRAWITEMSTRUCT, ODS_FOCUS, ODS_SELECTED};
impl Painter {
  pub(crate) unsafe fn preference_button(&self, item: &DRAWITEMSTRUCT, l: Layout, p: &Page) {
    let c = self.colors;
    let id = item.CtlID as usize;
    let (_, side, width) = Page::bounds(l);
    let focus = item.itemState & (ODS_FOCUS | ODS_SELECTED) != 0;
    let icon = [
      "\u{e774}", "\u{e7e8}", "\u{e765}", "\u{ea18}", "\u{e916}", "\u{e81c}", "\u{e99a}",
      "\u{e945}", "\u{e895}", "\u{e896}",
    ];
    self.fill(0, 0, l.width, 68, c.base);
    let align = if rtl() {
      DT_RIGHT | DT_RTLREADING
    } else {
      DT_LEFT
    };
    if id < FIRST {
      let i = id - NAV;
      if i >= 10 {
        return;
      }
      let h = ((l.height - FOOT - 117) / 10).clamp(26, 36);
      let selected = p.keys.get(p.first).is_some_and(|v| v.0 == i);
      if selected || focus {
        self.tile(
          [0, 1, side - 1, h - 2],
          6,
          c.panel,
          if focus { accent() } else { c.line },
        )
      }
      if selected {
        self.tile(
          [if rtl() { side - 4 } else { 1 }, h / 2 - 8, 3, 16],
          3,
          accent(),
          accent(),
        )
      }
      let color = if selected { c.text } else { c.muted };
      self.text(
        icon[i],
        [if rtl() { side - 32 } else { 4 }, 0, 28, h],
        5,
        color,
        DT_CENTER,
      );
      self.text(
        tr(9 + i),
        [if rtl() { 6 } else { 34 }, 0, side - 39, h],
        0,
        color,
        align,
      );
    } else {
      let Some(&(section, k)) = p.keys.get(p.first + id - FIRST) else {
        return;
      };
      self.tile(
        [0, 1, width - 1, 60],
        6,
        c.panel,
        if focus { accent() } else { c.line },
      );
      let icon = match k {
        0 => "\u{e774}",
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
      self.text(
        icon,
        [if rtl() { width - 42 } else { 6 }, 0, 36, 62],
        5,
        c.text,
        DT_CENTER,
      );
      let reset = (3..=6).contains(&k);
      let control = if reset {
        238
      } else if k == 1 {
        226
      } else if k == 2 {
        122
      } else {
        164
      };
      let start = if rtl() { control + 26 } else { 47 };
      let h = hint(k);
      let text_width = width - control - 76;
      self.text(
        title(k),
        [
          start,
          if h.is_empty() { 0 } else { 8 },
          text_width,
          if h.is_empty() { 62 } else { 23 },
        ],
        0,
        c.text,
        align,
      );
      if !h.is_empty() {
        self.text(h, [start, 31, text_width, 22], 1, c.muted, align)
      }
      let x = if rtl() { 15 } else { width - control - 15 };
      let control = if reset {
        let reset_x = if rtl() { x } else { x + control - 68 };
        self.tile([reset_x, 16, 68, 30], 5, c.panel, c.line);
        self.text(tr(51), [reset_x + 3, 16, 62, 30], 1, c.text, DT_CENTER);
        control - 74
      } else {
        control
      };
      let x = if reset && rtl() { x + 74 } else { x };
      self.tile([x, 16, control, 30], 5, c.panel, c.line);
      if k == 1 || k == 2 {
        let opts = settings::options(k);
        for (i, s) in opts.iter().enumerate() {
          let w = control / opts.len() as i32;
          let left = x + i as i32 * w;
          if settings::pref(k) == i {
            self.tile([left + 2, 18, w - 4, 26], 4, c.selected, c.line)
          }
          self.text(s, [left, 16, w, 30], 0, c.text, DT_CENTER)
        }
      } else {
        self.text(
          &p.value(k),
          [x + 7, 16, control - 33, 30],
          0,
          c.text,
          DT_CENTER,
        );
        self.text(
          if k >= 26 { "\u{e76c}" } else { "\u{e70d}" },
          [x + control - 27, 16, 25, 30],
          5,
          c.muted,
          DT_CENTER,
        )
      }
    }
    BitBlt(
      item.hDC,
      0,
      0,
      item.rcItem.right,
      item.rcItem.bottom,
      self.dc,
      0,
      0,
      SRCCOPY,
    );
  }
  pub(super) unsafe fn options_view(&self, out: HDC, l: Layout, v: &View, p: &Page) {
    self.copy(out, 0, 0, l.width + 1, STRIP);
    let c = self.colors;
    let mut y = STRIP;
    while y < l.height - FOOT {
      let h = (l.height - FOOT - y).min(96);
      self.fill(0, 0, l.width + 1, h + 1, c.base);
      if y == STRIP {
        let (edge, side, width) = Page::bounds(l);
        let x = if rtl() { l.width - edge - side } else { edge };
        self.tile([x, 6, side, 32], 5, c.panel, c.line);
        if p.query.is_empty() {
          self.text(
            tr(19),
            [x + 28, 6, side - 36, 32],
            0,
            c.muted,
            if rtl() {
              DT_RIGHT | DT_RTLREADING
            } else {
              DT_LEFT
            },
          )
        }
        self.text("\u{e721}", [x + 1, 6, 25, 32], 5, c.muted, DT_CENTER);
        self.text(
          p.keys
            .get(p.first)
            .map_or("No matching settings", |v| tr(9 + v.0)),
          [if rtl() { edge } else { edge + side + 24 }, 0, width, 40],
          2,
          c.text,
          if rtl() {
            DT_RIGHT | DT_RTLREADING
          } else {
            DT_LEFT
          },
        );
      }
      self.copy(out, 0, y, l.width + 1, h);
      y += h;
    }
    self.list_footer(
      out,
      l,
      v,
      if p.status.is_empty() {
        "Ctrl+F   Search     Tab   Move focus     Enter   Change     F1   Help"
      } else {
        p.status
      },
      tr(7),
    )
  }
}
