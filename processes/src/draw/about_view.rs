use super::*;
use about::*;
impl Painter {
  pub(super) unsafe fn about_view(&self, l: Layout, v: &View, p: &Page) {
    let c = self.colors;
    self.tools(l, &[PICK, MORE]);
    let (x, w) = column(l);
    if p.welcome {
      self.welcome(l, v, p);
      return;
    }
    self.at(STRIP);
    self.text("TrayPulse Toolkit", [x, 2, 400, 30], VALUE, c.text, DT_LEFT);
    let line = format!("Version {} · CPU and memory in your tray", version());
    self.text(&line, [x, 32, w, 20], BODY, c.muted, DT_LEFT);
    for (i, r) in ROWS.iter().enumerate() {
      self.at(ROW_TOP + i as i32 * ROW_STEP);
      let border = if p.focus == i { c.accent } else { c.line };
      self.tile([x, 0, w, ROW_STEP - 4], 12, c.panel, border);
      self.text(r.title, [x + 17, 5, w - 210, 22], BODY, c.text, DT_LEFT);
      self.text(r.hint, [x + 17, 25, w - 210, 20], SMALL, c.muted, DT_LEFT);
      let button = [x + w - 177, 9, 160, 32];
      self.tile(button, 9, c.field, c.line);
      self.text(r.button, button, BODY, c.text, DT_CENTER);
    }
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
    );
  }
  unsafe fn welcome(&self, l: Layout, v: &View, p: &Page) {
    let c = self.colors;
    let (x, w) = column(l);
    self.at(STRIP);
    self.text(
      "Welcome to TrayPulse",
      [x, 2, w, 30],
      VALUE,
      c.text,
      DT_LEFT,
    );
    self.text(
      "Three choices to start with. You can change them later in Settings.",
      [x, 32, w, 20],
      BODY,
      c.muted,
      DT_LEFT,
    );
    let hints = [
      "Light, dark or the same as Windows",
      "Show the memory and CPU icons when you sign in",
      "Closing this window keeps it ready in the tray, using some memory",
    ];
    for (i, (&k, hint)) in CHOICES.iter().zip(hints).enumerate() {
      self.at(ROW_TOP + i as i32 * ROW_STEP);
      let border = if p.focus == i { c.accent } else { c.line };
      self.tile([x, 0, w, ROW_STEP - 4], 12, c.panel, border);
      let space = w - THEMES - 50;
      let title = settings::title(k);
      self.text(title, [x + 17, 5, space, 22], BODY, c.text, DT_LEFT);
      self.text(hint, [x + 17, 25, space, 20], SMALL, c.muted, DT_LEFT);
      let options = settings::options(k);
      let (size, active) = if k == preferences::THEME {
        (THEMES, settings::pref(k))
      } else if k == settings::AUTO {
        (130, settings::auto() as usize)
      } else {
        (130, settings::pref(k))
      };
      let each = (size - 2) / options.len() as i32;
      let items = options.iter().map(|s| (each, *s)).collect::<Vec<_>>();
      self.segments([x + w - 17 - size, 9, 32], &items, active, BODY);
    }
    for (i, (icon, tip)) in about::TIPS.iter().enumerate() {
      self.at(TIPS_TOP + 10 + i as i32 * TIP_STEP);
      self.glyph(icon, [x + 13, 0, 26, TIP_STEP], c.muted);
      self.text(tip, [x + 49, 0, w - 66, TIP_STEP], BODY, c.text, DT_LEFT);
    }
    self.at(START_TOP);
    let button = [x, 0, START_SIZE.0, START_SIZE.1];
    let start = p.focus == CHOICES.len();
    self.tile(button, 9, c.accent, if start { c.text } else { c.accent });
    self.text("Start", button, STRONG, c.base, DT_CENTER);
    let status = services::system_status();
    self.footer(l, v, &status, v.cadence(), "");
  }
}
