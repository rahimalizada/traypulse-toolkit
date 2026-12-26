//! The tab and sub-tab that were open last, so the window opens there again.
use super::*;
use std::path::PathBuf;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Place {
  /// Index into `settings::PAGES`.
  pub tab: usize,
  /// The open entry in Performance, as `performance::Page::place` names it.
  pub device: String,
  /// The open section in Components, and in Settings.
  pub component: usize,
  pub section: usize,
  /// History shows the watched program.
  pub watch: bool,
}
/// Tests neither read nor change where the user was.
fn path() -> Option<PathBuf> {
  let root = std::env::var_os("LOCALAPPDATA").filter(|_| !cfg!(test))?;
  Some(PathBuf::from(root).join("TrayPulse Toolkit\\last-tab.txt"))
}
impl Place {
  pub fn load() -> Self {
    let text = path().and_then(|f| std::fs::read_to_string(f).ok());
    Self::parse(&text.unwrap_or_default())
  }
  pub fn save(&self) {
    if let Some(file) = path() {
      if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
      }
      let _ = std::fs::write(file, self.text());
    }
  }
  fn text(&self) -> String {
    format!(
      "tab={}\ndevice={}\ncomponent={}\nsection={}\nwatch={}\n",
      settings::PAGES[self.tab],
      self.device,
      self.component,
      self.section,
      u8::from(self.watch)
    )
  }
  fn parse(text: &str) -> Self {
    let mut p = Self::default();
    for (key, value) in text.lines().filter_map(|l| l.split_once('=')) {
      let number = |count: usize| value.parse().ok().filter(|&n| n < count).unwrap_or(0);
      match key {
        "tab" => {
          p.tab = settings::PAGES
            .iter()
            .position(|&s| s == value)
            .unwrap_or(0)
        }
        "device" => p.device = value.into(),
        "component" => p.component = number(components::SECTIONS.len()),
        "section" => p.section = number(settings::SECTIONS),
        "watch" => p.watch = value == "1",
        _ => {}
      }
    }
    p
  }
}
impl Window {
  /// Saves the open tab and sub-tab when they have changed.
  pub(super) fn remember(&mut self) {
    // The welcome page is no place to come back to.
    if self.about.as_ref().is_some_and(|p| p.welcome) {
      return;
    }
    let mut now = self.place.clone();
    now.tab = self.tab();
    if let Some(name) = self.page.as_ref().and_then(performance::Page::place) {
      now.device = name.into();
    }
    if let Some(p) = &self.components {
      now.component = p.section;
    }
    if let Some(section) = self.options.as_ref().and_then(settings::Page::section) {
      now.section = section;
    }
    if let Some(p) = &self.timeline {
      now.watch = p.q.watch;
    }
    if now != self.place {
      now.save();
      self.place = now;
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  #[test]
  fn a_place_survives_saving_and_damage() {
    let p = Place {
      tab: 6,
      device: "Disk 0 C: D:".into(),
      component: 3,
      section: 9,
      watch: true,
    };
    assert_eq!(Place::parse(&p.text()), p);
    let bad = "tab=Gone\ncomponent=99\nsection=-1\nnoise\nwatch=yes";
    assert_eq!(Place::parse(bad), Place::default());
  }
}
