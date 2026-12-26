mod about;
mod activity;
pub mod launch;
mod performance;
mod place;
pub use draw::{bytes, metric};
pub use tools::PACE;
mod browser;
mod draw;
mod info;
mod tools;
pub use browser::{Browser, Row, LABELS, MODES};
mod components;
#[path = "../../src/components.rs"]
mod config;
mod connections;
mod history;
mod placement;
#[path = "../../src/preferences.rs"]
mod preferences;
#[allow(dead_code)]
#[path = "../../src/rules.rs"]
mod rules;
mod run;
mod sample;
mod services;
mod settings;
mod startup;
mod widgets;

use info::wide;
pub use sample::{Monitor, Process, Sample};
use std::{
  cell::RefCell,
  collections::VecDeque,
  mem::{size_of, zeroed},
  ptr::{null, null_mut},
  sync::mpsc::{sync_channel, Receiver, SyncSender},
};
use windows_sys::{
  core::w,
  Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::{LibraryLoader::GetModuleHandleW, Threading::CreateMutexW},
    UI::{Controls::EM_SETSEL, HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
  },
};

// Logical pixels. Leave room for the toolbar.
pub fn tabs(width: i32) -> impl Iterator<Item = (&'static str, i32)> {
  let labels = [
    ("Processes", 56),
    ("Performance", 73),
    ("Services", 46),
    ("Startup", 42),
    ("Connections", 72),
    ("History", 41),
    ("Components", 74),
    ("Settings", 47),
    ("About", 36),
  ];
  let padding =
    ((width - MARGIN - 372 - labels.iter().map(|(_, w)| w).sum::<i32>()) / 9).clamp(0, 28);
  labels.into_iter().map(move |(name, w)| (name, w + padding))
}

const READY: u32 = WM_APP + 1;
const OWNER: u32 = WM_APP + 3;
const FILTER: u32 = WM_APP + 2;
const FRAME: u32 = WM_APP + 4;
const MIN_WIDTH: i32 = 940;
const MIN_HEIGHT: i32 = 560;
const TITLE_BAR: i32 = 48;
/// Where the pages start, under the title bar and the tabs.
const STRIP: i32 = 86;
const HEADER: i32 = 224;
const TOP: i32 = 277;
const ROW: i32 = 30;
const FOOT: i32 = 32;
const PICK_HINT: &str =
  "Pick a window\nPoint at any window. After three seconds its process is selected.";
/// What each page is for, in the order of `settings::PAGES`.
const PAGE_HINTS: [&str; 9] = [
  "Running programs and what they use. Click again for views.",
  "Live charts for each device.",
  "Browse and manage Windows services.",
  "Choose what starts with Windows.",
  "Network connections and open ports.",
  "Recorded readings and watched programs.",
  "Tray icons, monitors and warnings.",
  "Preferences, shortcuts and help.",
  "Version, links, privacy and licenses.",
];
const PANEL: i32 = 349;
const MARGIN: i32 = 13;
const BAR: i32 = 10;
/// Height of the details pane's own title.
const TIPS: i32 = 62;
const SLOTS: usize = 24;
const WIDTH: [i32; 7] = [0, 64, 66, 80, 96, 96, 64];

fn indent(depth: usize) -> i32 {
  (depth as i32 * 20).min(120)
}
fn inside([left, top, w, h]: [i32; 4], x: i32, y: i32) -> bool {
  (left..left + w).contains(&x) && (top..top + h).contains(&y)
}

fn values(p: &Process) -> [f64; 7] {
  [
    0.,
    p.pid as f64,
    p.cpu,
    p.memory,
    p.read,
    p.write,
    p.gpu.unwrap_or(0.),
  ]
}

#[derive(Default)]
pub struct View {
  elevation: launch::Elevation,
  owners: tools::Owners,
  pub browser: Browser,
  pub sample: Sample,
  pub history: VecDeque<[Option<f64>; 5]>,
  tracked: Option<browser::Key>,
  trend: VecDeque<[f64; 2]>,
  pub query: String,
  pub sort: usize,
  pub desc: bool,

  pub rows: Vec<Row>,
  counts: [usize; 3],
  sums: [[f64; 7]; 3],
  pub selected: Option<(u32, i64)>,

  pub pinned: bool,
  pub tips_hidden: bool,
  admin: Option<bool>,
  processor: String,
  pub first: i32,
  side_offset: i32,
  pub hidden: bool,
  pub failed: bool,
}

impl View {
  pub fn load() -> Self {
    Self {
      admin: launch::elevated(),
      processor: sample::processor_name(),
      browser: tools::load(),
      ..Default::default()
    }
  }
  pub fn status(&self) -> String {
    let s = &self.sample;
    let (threads, handles) = s.rows.iter().fold((0u64, 0u64), |(t, h), p| {
      (t + p.threads as u64, h + p.handles as u64)
    });
    let memory = s.cache_and_pool.map_or_else(String::new, |(cache, pool)| {
      format!(
        "     Cached  {}     Paged pool  {}",
        bytes(cache),
        bytes(pool)
      )
    });
    format!(
      "Threads  {threads}     Handles  {handles}{memory}     Up time  {}d {}h",
      s.uptime / 1440,
      s.uptime / 60 % 24
    )
  }
  /// Tooltips of the Processes page's column titles and details pane.
  fn hints(&self, l: Layout, add: &mut impl FnMut(i32, i32, i32, i32, &str)) {
    for slot in 0..SLOTS {
      let Some(i) = self.browser.visible(slot) else {
        break;
      };
      let help=match i{
        0=>"Friendly name and executable. Ctrl+click selects multiple processes.",
        2|17|18=>"Percentage of total logical CPU capacity",
        3=>"Resident working set, including shared pages",
        4|5|34|64=>"All process I/O, including file, network and device transfers per second",
        6=>"Busiest GPU engine",
        19=>"Private working set",
        20=>"Estimated shared working set",
        35..=37|41..=43=>"Cumulative process I/O since launch",
        38..=40=>"I/O operations per second",
        48=>"Account and connection state of the Windows session",
        60=>"May contain sensitive data. Check before exporting.",
        66|67=>"Observed physical disk bytes per second. A dash means tracking is unavailable or warming up.",
        68|69=>"Observed disk operations per second",
        70..=73=>"Observed since continuous sampling began, excluding unattributed operations",
        74..=76=>"TCP and UDP bytes per second. A dash means tracking is unavailable or warming up.",
        77=>"Relative impact estimated from the larger of CPU and GPU load. No wattage reading.",
        78=>"One-minute exponential average of estimated impact",
        _=>"Click to sort. Drag to reorder, or drag the left edge to resize.",
      };
      add(
        l.column(slot),
        l.header(),
        l.column(slot + 1) - l.column(slot),
        TOP - HEADER,
        &format!("{}\n{help}", LABELS[i]),
      );
    }
    if !l.side {
      return;
    }
    let (right, y) = (l.width - MARGIN, l.header() + 14);
    let copy = if self.selected.is_some() {
      "Copy details\nCopies the selected process's details."
    } else {
      "Copy details\nCopies the processor's name and the memory size."
    };
    add(right - 80, y, 29, 30, copy);
    add(
      right - 51,
      y,
      30,
      30,
      "Hide details\nCloses this pane. The toolbar button brings it back.",
    );
    if self.selected.is_some() {
      let [[x, y, w, h], tree] = l.side_buttons();
      add(
        x,
        y,
        w,
        h,
        "End task\nCloses the selected process. Unsaved work in it is lost.",
      );
      let [x, y, w, h] = tree;
      add(
        x,
        y,
        w,
        h,
        "End process tree\nCloses the selected process and every process it started.",
      );
    } else {
      let x = l.end + BAR + 17;
      let y = l.header() + TIPS - self.side_offset;
      if self.side_offset < 20 {
        add(x, y, l.panel - 38, 33, "Tips\nShows or hides the tips.");
      }
    }
  }
  pub fn access(&self) -> &'static str {
    match self.admin {
      Some(true) => "Administrator",
      Some(false) => "Standard user",
      None => "Access unknown",
    }
  }
  pub fn cadence(&self) -> &'static str {
    if self.failed {
      "Update failed"
    } else if self.browser.paused {
      "Paused · F5 to refresh"
    } else if !self.browser.hold.is_empty() {
      "Sort order held"
    } else {
      [
        "Updates every 1 s",
        "Updates every 2 s",
        "Updates every 5 s",
        "Updates every 500 ms",
      ][self.browser.interval]
    }
  }
  pub fn toggle_pin(&mut self) {
    unsafe {
      if SetWindowPos(
        GetActiveWindow(),
        if self.pinned {
          HWND_NOTOPMOST
        } else {
          HWND_TOPMOST
        },
        0,
        0,
        0,
        0,
        SWP_NOSIZE | SWP_NOMOVE,
      ) != 0
      {
        self.pinned = !self.pinned;
      }
    }
  }
  pub fn mask(&self) -> u128 {
    self.browser.fields().fold(0, |m, n| m | (1u128 << n))
  }
  /// Settles administrator rights before there is a window: restarting later
  /// shows as one window closing and another opening.
  fn restart_first(&mut self) -> bool {
    self.admin == Some(false)
      && activity::needed(self.mask())
      && self.elevation.restart(activity::Trace::start().err())
  }
  pub fn restart_if_denied(&mut self, sample: &Option<Sample>) -> bool {
    self
      .elevation
      .restart(sample.as_ref().and_then(|s| s.activity_error))
  }
  pub fn refresh(&mut self, sample: Option<Sample>) {
    self.failed = sample.is_none();
    if let Some(sample) = sample {
      if self.history.len() == 60 {
        self.history.pop_front();
      }
      self.history.push_back(sample.values);
      self.browser.observe(&sample);
      self.browser.limited = sample.activity_error.is_some();
      self.sample = sample;
      if self.selected.is_some() && self.selection().is_none() {
        self.side_offset = 0;
        self.selected = None;
        self.selected = self
          .browser
          .marks
          .iter()
          .find(|&&key| self.sample.rows.iter().any(|p| p.key() == key))
          .copied();
      }
      self.rebuild();
      let key = self.selected.filter(|_| self.browser.marks.len() == 1);
      if key != self.tracked {
        self.trend.clear();
        self.tracked = key;
      }
      if let Some(values) = key
        .and_then(|_| self.selection())
        .map(|p| [p.cpu, p.memory])
      {
        if self.trend.len() == 60 {
          self.trend.pop_front();
        }
        self.trend.push_back(values);
      }
    }
  }

  pub fn selection(&self) -> Option<&Process> {
    let key = self.selected?;
    self.sample.rows.iter().find(|p| (p.pid, p.started) == key)
  }

  pub fn columns(&self, width: i32) -> Vec<(usize, i32)> {
    let mut layout = Layout::new(width, 0, self.hidden);
    layout.configure(&self.browser);
    self
      .browser
      .fields()
      .skip(self.browser.offset)
      .zip(layout.widths.into_iter().skip(1))
      .take_while(|(_, w)| *w > 0)
      .collect()
  }
  pub fn sort_by(&mut self, index: usize) {
    self.browser.hold.clear();
    self.desc = if index == self.sort {
      !self.desc
    } else {
      index >= 2
    };
    self.sort = index;
    self.first = 0;
    self.rebuild();
  }
  fn click(&mut self, layout: Layout, x: i32, y: i32) {
    if x < MARGIN || x >= layout.end {
      return;
    }
    if (layout.header()..layout.top()).contains(&y) {
      let index = (0..SLOTS).find(|&i| x < layout.column(i + 1)).unwrap_or(6);
      let Some(index) = self.browser.visible(index) else {
        return;
      };
      self.sort_by(index);
    } else if (layout.top()..layout.height - FOOT).contains(&y) {
      let index = (self.first + (y - layout.top()) / ROW) as usize;
      let arrow = match self.rows.get(index) {
        Some(Row::Item(_, depth, _)) => x < MARGIN + 26 + indent(*depth),
        _ => x < MARGIN + 26,
      };
      self.activate(
        index,
        arrow,
        unsafe { GetKeyState(VK_CONTROL as i32) } < 0,
        unsafe { GetKeyState(VK_SHIFT as i32) } < 0,
      );
    }
  }
  pub fn activate(&mut self, index: usize, arrow: bool, ctrl: bool, shift: bool) {
    match self.rows.get(index).copied() {
      Some(Row::App(i)) => {
        let b = &mut self.browser;
        let g = &b.groups[i];
        if arrow {
          if !b.expanded.remove(&g.id) {
            b.expanded.insert(g.id.clone());
          }
          self.rebuild();
        } else {
          let clear = g
            .members
            .iter()
            .all(|&n| b.marks.contains(&self.sample.rows[n].key()));
          if !ctrl {
            b.marks.clear();
          }
          for &n in &g.members {
            let key = self.sample.rows[n].key();
            if clear {
              b.marks.remove(&key);
            } else {
              b.marks.insert(key);
            }
          }
          self.selected = b.marks.iter().next().copied();
          self.side_offset = 0;
          self.hidden = false;
        }
      }
      Some(Row::Group(i)) => {
        let g = &self.browser.groups[i];
        if ctrl {
          for &n in &g.members {
            self.browser.marks.insert(self.sample.rows[n].key());
          }
          self.selected = self.browser.marks.iter().next().copied();
          self.hidden = false;
          return;
        }
        if !self.browser.folded.remove(&g.id) {
          self.browser.folded.insert(g.id.clone());
        }
        self.rebuild();
      }
      Some(Row::Item(i, _, child)) if arrow => {
        let p = &self.sample.rows[i];
        let set = if child {
          &mut self.browser.closed
        } else {
          &mut self.browser.windows
        };
        if !set.remove(&p.key()) {
          set.insert(p.key());
        }
        self.rebuild();
      }
      Some(_) => self.select(index, ctrl, shift),
      None => {}
    }
  }
}

#[derive(Default, Clone, Copy)]
struct Layout {
  width: i32,
  height: i32,
  end: i32,
  side: bool,
  panel: i32,
  widths: [i32; SLOTS],
}

impl Layout {
  fn header(&self) -> i32 {
    match settings::pref(preferences::OVERVIEW) {
      2 => STRIP,
      0 if self.height > 0 && self.height < 640 => STRIP,
      _ => HEADER,
    }
  }
  fn top(&self) -> i32 {
    self.header() + TOP - HEADER
  }
  fn new(width: i32, height: i32, hidden: bool) -> Self {
    let side = width >= 950 && !hidden;
    Self {
      width,
      height,
      side,
      panel: PANEL,
      widths: {
        let mut w = [0; SLOTS];
        w[..7].copy_from_slice(&WIDTH);
        w
      },
      end: width - MARGIN - BAR - if side { PANEL } else { 0 },
    }
  }
  fn configure(&mut self, b: &Browser) {
    if self.side && b.panel > 0 {
      self.panel = b.panel.clamp(226, (self.width - 640).max(226));
      self.end = self.width - MARGIN - BAR - self.panel;
    }
    let mut space = self.end - MARGIN - 180;
    for (slot, cell) in self.widths.iter_mut().enumerate().skip(1) {
      let Some(field) = b.visible(slot) else {
        *cell = 0;
        continue;
      };
      let auto = match field {
        47..=51 | 57..=60 => 180,
        1..=6 => WIDTH[field],
        66 | 67 | 74 => 96,
        _ => ((LABELS[field].len() as i32) * 7 + 30).max(96),
      };
      let width = b.widths.get(&field).copied().unwrap_or(auto);
      *cell = if space >= 58 { width.min(space) } else { 0 };
      space -= *cell;
    }
  }
  /// Where the details stop: above the buttons when a process is selected.
  fn side_bottom(&self, selected: bool) -> i32 {
    self.height - FOOT - 1 - if selected { 56 } else { 0 }
  }
  /// End task and End process tree, at the bottom of the details pane.
  fn side_buttons(&self) -> [[i32; 4]; 2] {
    let left = self.end + BAR + 17;
    let w = (self.panel - 46) / 2;
    let y = self.side_bottom(true) + 12;
    [[left, y, w, 32], [left + w + 8, y, w, 32]]
  }
  fn page(self) -> i32 {
    ((self.height - self.top() - FOOT) / ROW).max(1)
  }
  fn column(self, i: usize) -> i32 {
    if i == 0 {
      MARGIN
    } else {
      self.end - self.widths[i..].iter().sum::<i32>()
    }
  }
}

/// A thin scroll bar: where it is and which part of the content shows.
pub struct Track {
  area: [i32; 4],
  total: i32,
  page: i32,
  first: i32,
}
impl Track {
  /// Top and height of the handle, if there is anything to scroll.
  fn grip(&self) -> Option<(i32, i32)> {
    let [_, top, _, height] = self.area;
    if self.page < 1 || self.total <= self.page || height < 40 {
      return None;
    }
    let size = (height * self.page / self.total).max(28);
    let past = self.total - self.page;
    let y = (height - size) as i64 * self.first.clamp(0, past) as i64 / past as i64;
    Some((top + y as i32, size))
  }
  /// The first item to show when the top of the handle is dragged to `y`.
  fn at(&self, y: i32) -> i32 {
    let Some((_, size)) = self.grip() else {
      return self.first;
    };
    let room = (self.area[3] - size).max(1);
    let past = (self.total - self.page) as i64;
    ((y - self.area[1]).clamp(0, room) as i64 * past / room as i64) as i32
  }
}

fn scale(n: i32, dpi: i32) -> i32 {
  (n * dpi + 48) / 96
}

// One request at a time keeps slow performance counters off the message loop.
enum Reply {
  History(Box<history::ResultSet>),
  Connections(connections::Snapshot),
  Startup(startup::Snapshot),
  Services(services::ResultSet),
  Processes(Option<Sample>),
}
enum Request {
  History(Box<history::Request>),
  Connections(Option<connections::Job>),
  Startup(Option<Box<startup::Job>>),
  Services(Option<services::Job>, bool),
  Stop,
  Pause,
  Read(u128, Option<browser::Key>),
}
struct Window {
  edit: HWND,
  tips: HWND,
  /// Each tooltip's area in pixels and its text.
  hints: Vec<([i32; 4], Vec<u16>)>,
  dpi: i32,
  layout: Layout,
  view: View,
  paint: draw::Painter,
  recorder: performance::Recorder,
  worker: Option<std::thread::JoinHandle<()>>,
  request: SyncSender<Request>,
  reply: Receiver<Reply>,
  page: Option<performance::Page>,
  services: Option<services::Page>,
  startup: Option<startup::Page>,
  connection: Option<connections::Page>,
  options: Option<settings::Page>,
  components: Option<components::Page>,
  about: Option<about::Page>,
  timeline: Option<history::Page>,
  kept: Kept,
  /// The tab and sub-tabs as last saved.
  place: place::Place,
  connection_target: Option<browser::Key>,
  service_target: Option<(u32, String)>,
  busy: bool,
  wheel: i32,
  drag: Option<(usize, i32, bool)>,
  /// The scroll bar being dragged and where its handle was caught.
  grab: Option<(usize, i32)>,
}

/// What the closed tabs last showed. They open with it and then update.
#[derive(Default)]
struct Kept {
  page: Option<performance::Page>,
  services: Option<services::Page>,
  startup: Option<startup::Page>,
  connection: Option<connections::Page>,
  timeline: Option<history::Page>,
}

/// Puts a closing tab away, and brings an opening one back.
fn swap<T>(open: bool, tab: &mut Option<T>, kept: &mut Option<T>, new: impl FnOnce() -> T) {
  if tab.is_some() {
    *kept = tab.take();
  }
  if open {
    *tab = Some(kept.take().unwrap_or_else(new));
  }
}

impl Drop for Window {
  fn drop(&mut self) {
    let _ = self.request.send(Request::Stop);
    if let Some(worker) = self.worker.take() {
      let _ = worker.join();
    }
  }
}
impl Window {
  unsafe fn create(hwnd: HWND, page: &'static str, view: View) -> Self {
    let edit = CreateWindowExW(
      0,
      w!("EDIT"),
      null(),
      WS_CHILD | ES_AUTOHSCROLL as u32,
      0,
      0,
      0,
      0,
      hwnd,
      1 as HMENU,
      GetModuleHandleW(null()),
      null(),
    );
    use windows_sys::Win32::UI::Controls::*;
    InitCommonControls();
    let tips = CreateWindowExW(
      WS_EX_TOPMOST,
      TOOLTIPS_CLASSW,
      null(),
      WS_POPUP | TTS_ALWAYSTIP | TTS_NOPREFIX,
      0,
      0,
      0,
      0,
      hwnd,
      null_mut(),
      GetModuleHandleW(null()),
      null(),
    );
    SendMessageW(tips, TTM_SETMAXTIPWIDTH, 0, 350);
    let (request, requests) = sync_channel(3);
    let (results, reply) = sync_channel(1);
    let target = hwnd as usize;
    let worker = std::thread::spawn(move || {
      let mut monitor = None;
      let mut services = None;
      let mut startup = None;
      let mut connection = None;
      let mut recorder: Option<history::Engine> = None;
      loop {
        let request = if let Some(e) = recorder.as_mut().filter(|e| e.active()) {
          match requests.recv_timeout(e.wait()) {
            Ok(r) => r,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
              e.poll(None);
              continue;
            }
            Err(_) => break,
          }
        } else if let Ok(r) = requests.recv() {
          r
        } else {
          break;
        };
        // Preferences are per thread, and some texts are made here.
        settings::initialize();
        if !matches!(request, Request::History(_)) {
          if let Some(e) = &mut recorder {
            e.release_view();
            if !e.active() {
              recorder = None
            }
          }
        }
        if !matches!(request, Request::Startup(_)) {
          startup = None;
        }
        if !matches!(request, Request::Connections(_)) {
          connection = None;
        }
        let reply = match request {
          Request::History(r) => {
            monitor = None;
            services = None;
            Reply::History(Box::new(
              recorder
                .get_or_insert_with(history::Engine::new)
                .request(*r),
            ))
          }
          Request::Connections(job) => {
            services = None;
            monitor = None;
            Reply::Connections(
              connection
                .get_or_insert_with(connections::Reader::default)
                .collect(job),
            )
          }
          Request::Startup(job) => {
            services = None;
            monitor = None;
            Reply::Startup(
              startup
                .get_or_insert_with(startup::Reader::new)
                .collect(job),
            )
          }
          Request::Stop => break,
          Request::Pause => {
            services = None;
            monitor = None;
            continue;
          }
          Request::Services(job, force) => {
            monitor = None;
            Reply::Services(
              services
                .get_or_insert_with(services::Reader::default)
                .collect(job, force),
            )
          }
          Request::Read(mask, key) => {
            services = None;
            let (source, mask) = if let Some(e) = recorder.as_mut().filter(|e| e.active()) {
              let mask = mask | e.mask();
              (&mut e.monitor, mask)
            } else {
              (&mut monitor, mask)
            };
            let monitor = source.get_or_insert_with(Monitor::new);
            monitor.details(key);
            Reply::Processes(monitor.sample(mask))
          }
        };
        if let Some(e) = &mut recorder {
          e.poll(Some(&reply));
        }
        if results.try_send(reply).is_err() {
          break;
        }
        PostMessageW(target as HWND, READY, 0, 0);
      }
    });
    let dpi = settings::dpi(hwnd);
    let mut window = Self {
      edit,
      tips,
      hints: Vec::new(),
      dpi,
      layout: Layout::default(),
      view,
      paint: draw::Painter::new(dpi),
      recorder: performance::Recorder::start(hwnd),
      worker: Some(worker),
      request,
      reply,
      page: None,
      services: None,
      startup: None,
      connection: None,
      options: None,
      components: None,
      about: None,
      timeline: None,
      kept: Kept::default(),
      place: place::Place::load(),
      connection_target: None,
      service_target: None,
      busy: false,
      wheel: 0,
      drag: None,
      grab: None,
    };
    let last = performance::Page::new().at(&window.place.device);
    window.kept.page = Some(last);
    window.restore_layout();
    settings::effects(hwnd);
    if page == "Processes" {
      window.resize(hwnd);
      SetTimer(hwnd, 1, settings::pace(false), None);
      window.tick()
    } else {
      window.switch_page(hwnd, page)
    }
    window
  }

  fn tick(&mut self) {
    if self.page.is_some()
      || self.options.is_some()
      || self.components.is_some()
      || self.about.is_some()
    {
      return;
    }
    if !self.busy {
      self.busy = self
        .request
        .try_send(if let Some(p) = &mut self.timeline {
          Request::History(Box::new(p.request()))
        } else if self.connection.is_some() {
          Request::Connections(None)
        } else if let Some(p) = &self.startup {
          if p.next.is_some_and(|t| t > std::time::Instant::now()) {
            return;
          }
          Request::Startup(None)
        } else if let Some(p) = &mut self.services {
          Request::Services(None, std::mem::take(&mut p.force))
        } else {
          Request::Read(
            self.view.mask(),
            self
              .view
              .selected
              .filter(|_| self.layout.side && self.view.browser.marks.len() == 1),
          )
        })
        .is_ok();
    }
  }

  unsafe fn tooltips(&mut self, hwnd: HWND) {
    use windows_sys::Win32::UI::Controls::*;
    let mut tool = TTTOOLINFOW {
      cbSize: size_of::<TTTOOLINFOW>() as u32,
      hwnd,
      uFlags: TTF_SUBCLASS,
      ..zeroed()
    };
    let l = self.layout;
    let mut hints = vec![];
    let mut add = |x: i32, y: i32, w: i32, h: i32, name: &str| {
      if w <= 0 {
        return;
      }
      let px = |n| scale(n, self.dpi);
      let rail = settings::rail();
      let area = [px(x + rail), px(y), px(x + w + rail), px(y + h)];
      hints.push((area, info::wide(name)));
    };
    let simple = |add: &mut dyn FnMut(i32, i32, i32, i32, &str)| {
      add(l.width - 45, 48, 32, 32, "More\nTools and options.");
      add(l.width - 85, 48, 32, 32, PICK_HINT);
    };
    if self.options.is_some() {
      {
        let (edge, side, _) = settings::Page::bounds(l);
        add(
          edge,
          STRIP + 4,
          side,
          32,
          "Search settings (Ctrl+F)\nFinds a setting by its name or description.",
        );
        let [x, y, w, h] = settings::Page::reset(l);
        add(
          x,
          y,
          w,
          h,
          &format!("Reset\n{}", settings::hint(settings::RESET)),
        )
      }
      simple(&mut add)
    } else if self.about.is_some() {
      simple(&mut add)
    } else if self.components.is_some() {
      let (edge, side, _) = settings::Page::bounds(l);
      add(
        edge,
        components::NAV_TOP,
        side,
        5 * settings::NAV_STEP,
        "Sections\nClick one, or use the left and right arrow keys.",
      );
      simple(&mut add)
    } else if let Some(p) = &self.timeline {
      p.hints(l, &mut add);
    } else if let Some(p) = &mut self.connection {
      for (right, _, label) in connections::BUTTONS {
        add(l.width - right - 16, 48, 32, 32, label)
      }
      let edges = p.edges(l);
      for (pos, line) in p
        .visible
        .iter()
        .skip(p.first)
        .take(connections::Page::slots(l))
        .enumerate()
      {
        let r = &p.rows[line.index];
        let y = services::LIST + pos as i32 * ROW;
        let label = format!("{}\n{}\n{}", r.app.name, r.app.label, p.note(r));
        add(edges[0], y, edges[1] - edges[0], ROW, label.trim());
        if line.count == 1 {
          for i in [3, 5] {
            let txt = r.text(i);
            let w = edges[i + 1] - edges[i];
            if self.paint.measure(&txt) > w - 22 {
              add(edges[i], y, w, ROW, &txt)
            }
          }
        }
      }
      p.hints_dirty = false;
      add(MARGIN,STRIP,l.width-2*MARGIN,36,"Click to sort. Filter by protocol or status. Drag a divider to resize or double-click to reset.");
    } else if let Some(p) = &mut self.startup {
      for (right, _, label) in startup::BUTTONS {
        add(l.width - right - 16, 48, 32, 32, label);
      }
      let edges = p.edges(l);
      for (pos, &n) in p
        .visible
        .iter()
        .skip(p.first)
        .take(startup::Page::slots(l))
        .enumerate()
      {
        let item = &p.rows[n];
        for col in [0, 1, 2, 3, 4] {
          let w = edges[col + 1] - edges[col];
          let hint = format!("{}\n{}", item.name, item.raw);
          let text = if col == 0 { &hint } else { item.text(col) };
          if col == 0 || !text.is_empty() && self.paint.measure(text) > w - 24 {
            add(edges[col], services::LIST + pos as i32 * ROW, w, ROW, text);
          }
        }
      }
      p.hints_dirty = false;
      add(MARGIN,STRIP,l.width-2*MARGIN,36,"Click to sort. Right-click to filter locations. Drag a divider to resize or double-click to reset.");
    } else if let Some(p) = &mut self.services {
      for (right, _, label) in services::BUTTONS {
        add(l.width - right - 16, 48, 32, 32, label);
      }
      let edges = p.edges(l);
      for (pos, &n) in p
        .visible
        .iter()
        .skip(p.first)
        .take(services::Page::slots(l))
        .enumerate()
      {
        let item = &p.rows[n];
        for col in [0, 1, 3, 4, 5] {
          let w = edges[col + 1] - edges[col];
          let text = item.text(col);
          if !text.is_empty() && self.paint.measure(text) > w - 24 {
            add(edges[col], services::LIST + pos as i32 * ROW, w, ROW, text);
          }
        }
      }
      p.hints_dirty = false;
      add(MARGIN,STRIP,l.width-2*MARGIN,36,"Click to sort. Right-click to filter a column. Drag a divider to resize or double-click to reset.");
    } else if self.page.is_none() {
      for (right, label) in [
        (350, "Apps\nGroups processes by the app they belong to."),
        (317, "Tree\nShows each process under the one that started it."),
        (284, "List\nShows every process on its own line."),
        (251, "Columns and layout\nChoose, order and fit the columns."),
        (206, "Focus list\nShows only the programs on your focus list. Click again to show all."),
        (166, "Hide system session\nLeaves out the processes Windows runs in the background. Click again to show them."),
        (126, "Details pane\nShows or hides the details beside the list."),
        (69, PICK_HINT),
        (29, "More\nTools, export and actions for the selected process."),
      ] {
        add(l.width - right - 16, 48, 32, 32, label);
      }
    } else {
      add(
        l.width - 45,
        48,
        32,
        32,
        "More\nDevice, chart and core options.",
      );
      add(l.width - 85, 48, 32, 32, PICK_HINT);
      let tabs = self.page.as_ref().map_or(0, |p| p.tabs.get());
      if tabs > 0 {
        let y = performance::START + 20;
        let [(first, _), (second, _)] = performance::TABS;
        add(
          tabs,
          y,
          first,
          31,
          "Overview\nOne large chart with the device's main readings.",
        );
        add(
          tabs + first,
          y,
          second,
          31,
          "Details\nA chart for every reading of the device.",
        );
      }
    }
    let mut left = MARGIN;
    for (i, (_, width)) in tabs(l.width).enumerate() {
      let text = format!("{}\n{}", settings::PAGES[i], PAGE_HINTS[i]);
      if settings::rail() > 0 {
        add(-42, 38 + 38 * i as i32, 42, 38, &text);
        continue;
      }
      add(left, 49, width, 32, &text);
      left += width;
    }
    let size = if IsZoomed(hwnd) == 0 {
      "Maximize\nFills the screen with the window."
    } else {
      "Restore\nBrings the window back to its earlier size."
    };
    for (i, text) in [
      "Close\nCloses the window. The tray icons keep running.",
      size,
      "Minimize\nHides the window in the taskbar.",
      "Keep on top\nKeeps the window above all others. Click again to turn off.",
    ]
    .iter()
    .enumerate()
    {
      add(l.width - 46 * (i as i32 + 1), 0, 46, 32, text);
    }
    if self.options.is_none() && self.about.is_none() {
      let center = l.width / 2;
      let search = "Search (Ctrl+F)\nFilters what the open page shows.";
      add(center - 192, 8, 34, 32, search);
      let clear = GetWindowTextLengthW(self.edit) > 0;
      let text = if clear {
        "Clear search\nEmpties the search box and shows everything again."
      } else {
        search
      };
      add(center + 141, 8, 51, 32, text);
    }
    let foot = l.height - FOOT + 5;
    add(
      l.width - 326,
      foot,
      152,
      22,
      "Update interval\nChoose how often the readings are refreshed.",
    );
    let text = if self.view.browser.paused {
      "Resume (Space)\nStarts updating the readings again."
    } else {
      "Pause (Space)\nStops updating the readings until you resume."
    };
    add(l.width - 173, foot, 28, 22, text);
    let access = match self.view.admin {
      Some(true) => "Administrator\nTrayPulse can read and manage most programs.",
      Some(false) => "Standard user\nSome details and actions of other programs are unavailable.",
      None => "Access unknown\nWindows did not say which rights TrayPulse runs with.",
    };
    add(l.width - 136, foot, 136 - MARGIN, 22, access);
    if self.page.is_none()
      && self.services.is_none()
      && self.startup.is_none()
      && self.connection.is_none()
      && self.options.is_none()
      && self.components.is_none()
      && self.about.is_none()
      && self.timeline.is_none()
    {
      self.view.hints(l, &mut add);
    }
    if hints == self.hints {
      return; // An open tooltip stays.
    }
    for id in 1..=self.hints.len() {
      tool.uId = id;
      SendMessageW(self.tips, TTM_DELTOOLW, 0, &tool as *const _ as isize);
    }
    self.hints = hints;
    for (i, (area, text)) in self.hints.iter_mut().enumerate() {
      let [left, top, right, bottom] = *area;
      tool.uId = i + 1;
      tool.rect = RECT {
        left,
        top,
        right,
        bottom,
      };
      tool.lpszText = text.as_mut_ptr();
      SendMessageW(self.tips, TTM_ADDTOOLW, 0, &tool as *const _ as isize);
    }
  }

  unsafe fn receive(&mut self, hwnd: HWND) {
    if let Ok(reply) = self.reply.try_recv() {
      self.busy = false;
      let sample = match reply {
        Reply::History(result) if self.timeline.is_some() => {
          let p = self.timeline.as_mut().unwrap();
          p.refresh(*result);
          if p.pending {
            self.tick()
          }
          self.update(hwnd);
          return;
        }
        Reply::Connections(result) if self.connection.is_some() => {
          self
            .connection
            .as_mut()
            .unwrap()
            .refresh(result, self.layout);
          self.update(hwnd);
          return;
        }
        Reply::Startup(result) if self.startup.is_some() => {
          self.startup.as_mut().unwrap().refresh(result, self.layout);
          self.update(hwnd);
          return;
        }
        Reply::Services(result) if self.services.is_some() => {
          self.services.as_mut().unwrap().refresh(result, self.layout);
          self.update(hwnd);
          return;
        }
        Reply::Processes(sample) if self.tab() == 0 => sample,
        _ => {
          if (!self.view.browser.paused
            || self.timeline.is_some()
            || self.connection_target.is_some()
            || self.connection.as_ref().is_some_and(|p| p.loading))
            && IsIconic(hwnd) == 0
          {
            self.tick();
          }
          return;
        }
      };
      if self.view.restart_if_denied(&sample) {
        PostMessageW(hwnd, WM_CLOSE, 1, 0);
        return;
      }
      // The first reading after another tab has no rates yet. Keep the last list until the next.
      if sample.as_ref().is_some_and(|s| s.values[0].is_none())
        && !self.view.sample.rows.is_empty()
        && !self.view.browser.paused
        && self.connection_target.is_none()
        && self.service_target.is_none()
      {
        return;
      }
      let limited = self.view.browser.limited;
      self.view.refresh(sample);
      if let Some(key) = self.connection_target.take() {
        if self.view.sample.rows.iter().any(|r| r.key() == key) {
          tools::jump(&mut self.view, key);
          SetWindowTextW(self.edit, w!(""));
        } else {
          MessageBoxW(
            hwnd,
            w!("The selected process exited or changed."),
            w!("TrayPulse"),
            MB_OK,
          );
        }
      }
      if let Some((pid, name)) = self.service_target.take() {
        if let Some(key) = self
          .view
          .sample
          .rows
          .iter()
          .find(|row| {
            row.pid == pid
              && row
                .services
                .lines()
                .any(|s| s.split(" · ").next() == Some(name.as_str()))
          })
          .map(Process::key)
        {
          tools::jump(&mut self.view, key);
          SetWindowTextW(self.edit, w!(""));
        } else {
          MessageBoxW(
            hwnd,
            w!("The service host changed or is unavailable. Refresh Services and try again."),
            w!("TrayPulse"),
            MB_OK,
          );
        }
      }
      if self.view.browser.paused {
        let _ = self.request.try_send(Request::Pause);
      }
      if limited != self.view.browser.limited {
        self.resize(hwnd);
      } else {
        self.update(hwnd);
      }
    }
  }
  /// Takes the readings the recorder has made, also while another tab is open.
  unsafe fn record(&mut self, hwnd: HWND) {
    while let Some(frame) = self.recorder.next() {
      if let Some(p) = &mut self.components {
        p.data = components::readings(&frame);
      }
      let page = match &mut self.page {
        Some(p) => p,
        None => self.kept.page.get_or_insert_with(performance::Page::new),
      };
      page.refresh(frame, self.layout);
    }
    if self.page.is_some() || self.components.as_ref().is_some_and(|p| p.section == 3) {
      self.update(hwnd);
    }
  }
  unsafe fn resize(&mut self, hwnd: HWND) {
    let mut rect: RECT = zeroed();
    GetClientRect(hwnd, &mut rect);
    let dpi = settings::dpi(hwnd);
    if dpi != self.dpi {
      self.dpi = dpi;
      self.paint = draw::Painter::new(dpi);
    }
    let px = |v| scale(v, dpi);
    let mut l = Layout::new(
      rect.right * 96 / dpi - settings::rail(),
      rect.bottom * 96 / dpi,
      self.view.hidden,
    );
    l.configure(&self.view.browser);
    self.layout = l;
    self.tooltips(hwnd);
    SendMessageW(self.edit, WM_SETFONT, self.paint.font() as usize, 1);
    MoveWindow(
      self.edit,
      px(l.width / 2 - 158 + settings::rail()),
      px(15),
      px(290),
      px(19),
      1,
    );
    if let Some(p) = &mut self.page {
      p.clamp(l);
    }
    if self.options.is_some() {
      self.preferences_layout(hwnd);
    }
    self.update(hwnd);
  }

  unsafe fn component_section(&mut self, hwnd: HWND, section: usize) {
    if let Some(p) = &mut self.components {
      if p.section != section {
        p.section = section;
        p.rebuild();
        p.status = "";
        if section == 3 {
          self.recorder.once();
        }
      }
      self.update(hwnd)
    }
  }
  unsafe fn switch_page(&mut self, hwnd: HWND, name: &str) {
    let welcome = name == "Welcome";
    let performance = name == "Performance";
    let services = name == "Services";
    let startup = name == "Startup";
    let connection = name == "Connections";
    let options = name == "Settings";
    let components = name == "Components";
    let about = welcome || name == "About";
    if let Some(p) = self.about.as_mut().filter(|p| about && p.welcome) {
      *p = about::Page::default();
      self.update(hwnd);
      return;
    }
    let timeline = name == "History";
    if self.page.is_some() == performance
      && self.services.is_some() == services
      && self.startup.is_some() == startup
      && self.connection.is_some() == connection
      && self.options.is_some() == options
      && self.components.is_some() == components
      && self.about.is_some() == about
      && self.timeline.is_some() == timeline
    {
      return;
    }
    if self.services.as_ref().is_some_and(|p| p.working)
      || self.startup.as_ref().is_some_and(|p| p.working)
      || self.connection.as_ref().is_some_and(|p| p.working)
    {
      return;
    }
    self.record_layout();
    if let Some(p) = &mut self.options {
      p.remove();
      SendMessageW(
        self.edit,
        windows_sys::Win32::UI::Controls::EM_SETCUEBANNER,
        0,
        w!("") as isize,
      );
    }
    self.options = options.then(|| settings::Page::new().at(self.place.section));
    let kept = &mut self.kept;
    swap(
      performance,
      &mut self.page,
      &mut kept.page,
      performance::Page::new,
    );
    swap(
      services,
      &mut self.services,
      &mut kept.services,
      services::Page::new,
    );
    swap(
      startup,
      &mut self.startup,
      &mut kept.startup,
      startup::Page::new,
    );
    swap(
      connection,
      &mut self.connection,
      &mut kept.connection,
      connections::Page::new,
    );
    swap(timeline, &mut self.timeline, &mut kept.timeline, || {
      let mut p = history::Page::default();
      if self.place.watch {
        (p.q.watch, p.sort, p.desc) = (true, 19, true);
      }
      p
    });
    if let Some(p) = &mut self.page {
      p.hover = None;
    }
    if let Some(p) = &mut self.services {
      (p.loading, p.drag) = (true, None);
      p.notice.clear();
    }
    if let Some(p) = &mut self.startup {
      (p.loading, p.drag, p.next) = (true, None, None);
    }
    if let Some(p) = &mut self.connection {
      (p.loading, p.drag, p.editing) = (true, None, None);
      p.notice.clear();
    }
    if let Some(p) = &mut self.timeline {
      (p.pending, p.drag, p.hover, p.prompt) = (true, None, None, 0);
      p.notice.clear();
    }
    self.components = components.then(components::Page::new);
    self.about = about.then(|| {
      if welcome {
        about::Page::welcome()
      } else {
        about::Page::default()
      }
    });
    if components {
      self.component_section(hwnd, self.place.component);
    }
    if performance || components || options || about {
      let _ = self.request.try_send(Request::Pause);
    }
    self.restore_layout();
    self.restart_timer(hwnd);
    self.drag = None;
    self.grab = None;
    KillTimer(hwnd, 2);
    let text = if let Some(p) = &self.page {
      &p.search
    } else if let Some(p) = &self.services {
      &p.query
    } else if let Some(p) = &self.startup {
      &p.query
    } else if let Some(p) = &self.connection {
      &p.query
    } else if let Some(p) = &self.timeline {
      &p.search
    } else if components || options || about {
      ""
    } else {
      &self.view.query
    };
    SetWindowTextW(self.edit, info::wide(text).as_ptr());
    ShowWindow(self.edit, if text.is_empty() { SW_HIDE } else { SW_SHOWNA });
    self.resize(hwnd);
    if !self.view.browser.paused
      || services
      || startup
      || connection
      || timeline
      || components
      || options
      || about
    {
      self.tick();
    }
  }

  /// The open page's place in the tab bar.
  pub fn tab(&self) -> usize {
    [
      self.page.is_some(),
      self.services.is_some(),
      self.startup.is_some(),
      self.connection.is_some(),
      self.timeline.is_some(),
      self.components.is_some(),
      self.options.is_some(),
      self.about.is_some(),
    ]
    .iter()
    .position(|&open| open)
    .map_or(0, |i| i + 1)
  }
  /// Scrolls the process list so the row the keys are on can be seen.
  unsafe fn show_cursor(&mut self, hwnd: HWND) {
    if let Some(n) = self.view.cursor() {
      let v = &mut self.view;
      v.first = v
        .first
        .clamp((n as i32 - self.layout.page() + 1).max(0), n as i32);
    }
    self.update(hwnd);
  }
  /// Pages whose toolbar has only the two buttons every page has.
  fn simple_page(&self) -> bool {
    self.page.is_some()
      || self.options.is_some()
      || self.components.is_some()
      || self.about.is_some()
  }
  unsafe fn page_menu(&mut self, hwnd: HWND) {
    if let Some(p) = &mut self.page {
      let id = p.options(hwnd, self.layout);
      self.perf_action(hwnd, id);
    } else {
      tools::menu(hwnd, self, 3);
    }
  }
  unsafe fn restart_timer(&self, hwnd: HWND) {
    if self.options.is_some() || self.about.is_some() {
      KillTimer(hwnd, 1);
      return;
    }
    let pace = if self.timeline.is_some() {
      1000 / history::TICK as u32
    } else if self.components.is_some() {
      1000
    } else if self.connection.is_some() {
      settings::pace(true)
    } else {
      tools::PACE[self.view.browser.interval]
    };
    SetTimer(hwnd, 1, pace, None);
  }
  /// The status bar's refresh interval, for the page that is open.
  unsafe fn interval_menu(&mut self, hwnd: HWND) {
    let current = if self.connection.is_some() {
      settings::pref(preferences::CONNECTION)
    } else {
      self.view.browser.interval
    };
    let id = tools::interval(hwnd, current);
    if id == 0 {
      return;
    }
    if self.connection.is_some() {
      settings::set(preferences::CONNECTION, (id - 70) as u8);
    } else {
      self.view.browser.interval = id - 70;
    }
    self.restart_timer(hwnd);
    self.update(hwnd);
  }

  /// Every scroll bar on the open page.
  fn tracks(&self) -> Vec<Track> {
    let l = self.layout;
    let list = |top: i32, bottom: i32, total: usize, page: usize, first: usize| Track {
      area: [l.width - MARGIN - BAR, top, BAR, bottom - top],
      total: total as i32,
      page: page as i32,
      first: first as i32,
    };
    let bottom = l.height - FOOT;
    let end = bottom - services::SUMMARY;
    if self.about.is_some() {
      vec![]
    } else if let Some(p) = &self.options {
      let slots = settings::Page::slots(l);
      let mut t = list(settings::CARDS, bottom, p.keys.len(), slots, p.first);
      t.area[0] = l.width - 12;
      vec![t]
    } else if let Some(p) = &self.components {
      let slots = components::Page::slots(l);
      let mut t = list(settings::CARDS, bottom, p.rows.len(), slots, p.first);
      t.area[0] = l.width - 12;
      vec![t]
    } else if let Some(p) = &self.timeline {
      let top = p.table(l) + history::ROWS;
      vec![list(top, end, p.visible.len(), p.slots(l), p.first)]
    } else if let Some(p) = &self.connection {
      let slots = connections::Page::slots(l);
      vec![list(services::LIST, end, p.visible.len(), slots, p.first)]
    } else if let Some(p) = &self.startup {
      let slots = startup::Page::slots(l);
      vec![list(services::LIST, end, p.visible.len(), slots, p.first)]
    } else if let Some(p) = &self.services {
      let slots = services::Page::slots(l);
      vec![list(services::LIST, end, p.visible.len(), slots, p.first)]
    } else if let Some(p) = &self.page {
      let count = p.entries();
      let slots = performance::Page::slots(l);
      let mut rail = list(performance::START, bottom, count, slots, p.first);
      rail.area[0] = performance::RAIL + 6;
      let room = (bottom - p.top() - 2).max(0);
      let content = list(p.top(), bottom - 2, p.height(l), room as usize, p.offset);
      vec![rail, content]
    } else {
      let v = &self.view;
      let mut rows = list(
        l.top(),
        bottom - 2,
        v.rows.len(),
        l.page() as usize,
        v.first as usize,
      );
      rows.area[0] = l.end;
      let mut tracks = vec![rows];
      if l.side {
        let top = l.header() + TIPS;
        let bottom = l.side_bottom(v.selected.is_some());
        tracks.push(list(
          top,
          bottom,
          self.paint.detail_height as usize,
          (bottom - top).max(0) as usize,
          v.side_offset as usize,
        ));
      }
      tracks
    }
  }
  unsafe fn scroll_to(&mut self, hwnd: HWND, track: usize, first: i32) {
    let first = first.max(0) as usize;
    if self.options.is_some() {
      let delta = first as isize - self.options.as_ref().map_or(0, |p| p.first as isize);
      if delta != 0 {
        self.preference_scroll(hwnd, -1, delta);
      }
      return;
    }
    if let Some(p) = &mut self.components {
      p.first = first;
      p.focus = p
        .focus
        .clamp(first, first + components::Page::slots(self.layout) - 1);
    } else if let Some(p) = &mut self.timeline {
      p.first = first;
    } else if let Some(p) = &mut self.connection {
      p.first = first;
      p.hints_dirty = true;
    } else if let Some(p) = &mut self.startup {
      p.first = first;
      p.hints_dirty = true;
    } else if let Some(p) = &mut self.services {
      p.first = first;
      p.hints_dirty = true;
    } else if let Some(p) = &mut self.page {
      if track == 0 {
        p.first = first;
      } else {
        p.offset = first;
      }
    } else if track == 0 {
      self.view.first = first as i32;
    } else {
      self.view.side_offset = first as i32;
    }
    self.update(hwnd);
  }
  /// Mouse input that belongs to a scroll bar. Returns whether it was used.
  unsafe fn scroll_mouse(&mut self, hwnd: HWND, msg: u32, x: i32, y: i32) -> bool {
    if msg == WM_LBUTTONUP {
      if self.grab.take().is_none() {
        return false;
      }
      ReleaseCapture();
      return true;
    }
    if msg == WM_MOUSEMOVE {
      let Some((i, caught)) = self.grab else {
        return false;
      };
      if let Some(t) = self.tracks().get(i) {
        let first = t.at(y - caught);
        if first != t.first {
          self.scroll_to(hwnd, i, first);
        }
      }
      return true;
    }
    for (i, t) in self.tracks().into_iter().enumerate() {
      let Some((top, height)) = t.grip().filter(|_| inside(t.area, x, y)) else {
        continue;
      };
      if (top..top + height).contains(&y) {
        self.grab = Some((i, y - top));
        SetCapture(hwnd);
      } else {
        let step = if y < top { -t.page } else { t.page };
        let past = t.total - t.page;
        self.scroll_to(hwnd, i, (t.first + step).clamp(0, past));
      }
      return true;
    }
    false
  }

  unsafe fn perf_action(&mut self, hwnd: HWND, cmd: usize) {
    match cmd {
      5 => {
        if let Some(p) = &self.page {
          tools::clipboard(hwnd, &p.export());
        }
      }
      6 => {
        self.view.browser.paused = !self.view.browser.paused;
        if self.view.browser.paused {
          let _ = self.request.try_send(Request::Pause);
        } else {
          self.tick();
        }
      }
      7 => self.recorder.once(),
      _ => {}
    }
    self.update(hwnd);
  }

  unsafe fn update(&mut self, hwnd: HWND) {
    self.remember();
    // The table pages say themselves when their tooltips change.
    if self.connection.is_none() && self.startup.is_none() && self.services.is_none() {
      self.tooltips(hwnd);
    }
    let browser = &self.view.browser;
    let pace = (!browser.paused).then_some(tools::PACE[browser.interval]);
    self.recorder.run(pace);
    let l = self.layout;
    if let Some(p) = &mut self.connection {
      let last = p.visible.len().saturating_sub(connections::Page::slots(l));
      p.first = p.first.min(last);
      if p.hints_dirty {
        self.tooltips(hwnd);
      }
    }
    if let Some(p) = &mut self.startup {
      let last = p.visible.len().saturating_sub(startup::Page::slots(l));
      p.first = p.first.min(last);
      if p.hints_dirty {
        self.tooltips(hwnd);
      }
    }
    if let Some(p) = &mut self.services {
      let last = p.visible.len().saturating_sub(services::Page::slots(l));
      p.first = p.first.min(last);
      if p.hints_dirty {
        self.tooltips(hwnd);
      }
    }
    if self.page.is_some()
      || self.services.is_some()
      || self.startup.is_some()
      || self.connection.is_some()
      || self.options.is_some()
      || self.components.is_some()
      || self.about.is_some()
      || self.timeline.is_some()
    {
      InvalidateRect(hwnd, null(), 0);
      return;
    }
    let page = self.layout.page();
    let count = self.view.rows.len() as i32;
    self.view.first = self.view.first.clamp(0, (count - page).max(0));
    InvalidateRect(hwnd, null(), 0);
  }

  unsafe fn scroll(&mut self, code: i32) {
    let first = self.view.first;
    let page = self.layout.page();
    self.view.first = match code {
      SB_TOP => 0,
      SB_BOTTOM => self.view.rows.len() as i32,
      SB_LINEUP => first - 1,
      SB_LINEDOWN => first + 1,
      SB_PAGEUP => first - page,
      SB_PAGEDOWN => first + page,
      _ => first,
    }
  }
}

// Windows can send nested notifications while a child control is being laid out.
thread_local! {
  static APP: RefCell<Option<Window>> = const { RefCell::new(None) };
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
  match msg {
    WM_DRAWITEM => {
      return settings::draw_item(&*(lp as *const windows_sys::Win32::UI::Controls::DRAWITEMSTRUCT))
    }
    WM_COMMAND if (settings::NAV..settings::FIRST + 200).contains(&wp) => {
      PostMessageW(hwnd, settings::ACTION, wp, lp);
      return 0;
    }
    WM_CLOSE
      if wp == 0
        && settings::pref(preferences::HIDE) != 0
        && !settings::current_tray().is_null()
        && IsWindowVisible(hwnd) != 0
        && launch::elevated() != Some(true) =>
    {
      placement::save(hwnd);
      ShowWindow(hwnd, SW_HIDE);
      KillTimer(hwnd, 1);
      SetTimer(hwnd, 9, 2000, None);
      APP.with(|a| {
        if let Ok(app) = a.try_borrow() {
          if let Some(win) = app.as_ref() {
            let _ = win.request.try_send(Request::Pause);
          }
        }
      });
      return 0;
    }
    WM_CREATE => {
      let start = (*(lp as *const CREATESTRUCTW)).lpCreateParams;
      let Some((page, view)) = (*start.cast::<Start>()).take() else {
        return -1;
      };
      let window = Window::create(hwnd, page, view);
      APP.with(|a| *a.borrow_mut() = Some(window));
      return 0;
    }
    WM_EXITSIZEMOVE => {
      placement::save(hwnd);
      return 0;
    }
    WM_DESTROY => {
      placement::save(hwnd);
      KillTimer(hwnd, 1);
      APP.with(|a| {
        if let Ok(mut state) = a.try_borrow_mut() {
          if let Some(w) = state.take() {
            w.record_layout();
          }
        }
      });
      PostQuitMessage(0);
      return 0;
    }
    WM_NCCALCSIZE if wp != 0 => {
      let rect = &mut *(lp as *mut RECT);
      let top = rect.top;
      DefWindowProcW(hwnd, msg, wp, lp);
      rect.top = top
        + if IsZoomed(hwnd) != 0 {
          GetSystemMetricsForDpi(SM_CYSIZEFRAME, GetDpiForWindow(hwnd))
            + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, GetDpiForWindow(hwnd))
        } else {
          1
        };
      return 0;
    }
    WM_NCHITTEST => {
      let mut pt = POINT {
        x: lp as i16 as i32,
        y: (lp >> 16) as i16 as i32,
      };
      ScreenToClient(hwnd, &mut pt);
      let mut r = zeroed();
      GetClientRect(hwnd, &mut r);
      let dpi = settings::dpi(hwnd);
      if pt.y >= 0 && pt.y < scale(TITLE_BAR, dpi) && pt.x >= 0 && pt.x < r.right {
        if pt.y < scale(4, dpi) && IsZoomed(hwnd) == 0 {
          return HTTOP as isize;
        }
        if pt.x >= r.right - scale(184, dpi) && pt.y < scale(32, dpi)
          || (pt.x - (r.right + scale(settings::rail(), dpi)) / 2).abs() < scale(192, dpi)
        {
          return HTCLIENT as isize;
        }
        return HTCAPTION as isize;
      }
      return DefWindowProcW(hwnd, msg, wp, lp);
    }
    WM_ERASEBKGND => return 1,
    // The Settings cards paint every pixel, so Windows must not fill them first.
    WM_CTLCOLORBTN => return GetStockObject(NULL_BRUSH) as isize,
    WM_GETMINMAXINFO => {
      let dpi = settings::dpi(hwnd);
      (*(lp as *mut MINMAXINFO)).ptMinTrackSize = POINT {
        x: scale(MIN_WIDTH, dpi),
        y: scale(MIN_HEIGHT, dpi),
      };
      return 0;
    }
    WM_DPICHANGED => {
      let r = &*(lp as *const RECT);
      SetWindowPos(
        hwnd,
        null_mut(),
        r.left,
        r.top,
        r.right - r.left,
        r.bottom - r.top,
        SWP_NOZORDER | SWP_NOACTIVATE,
      );
      return 0;
    }
    WM_IME_STARTCOMPOSITION => {
      focus_search(GetDlgItem(hwnd, 1));
      return DefWindowProcW(hwnd, msg, wp, lp);
    }
    WM_COMMAND if (wp >> 16) as u32 == EN_KILLFOCUS => {
      let edit = lp as HWND;
      if GetWindowTextLengthW(edit) == 0 {
        ShowWindow(edit, SW_HIDE);
        InvalidateRect(hwnd, null(), 0);
      }
      return 0;
    }
    WM_COMMAND if (wp >> 16) as u32 == EN_CHANGE => {
      PostMessageW(hwnd, FILTER, 0, 0);
      return 0;
    }
    WM_LBUTTONDOWN => {
      SetFocus(hwnd);
    }
    WM_LBUTTONDBLCLK
    | WM_MOUSEMOVE
    | OWNER
    | WM_LBUTTONUP
    | WM_MOUSEHWHEEL
    | WM_CONTEXTMENU
    | settings::ACTION
    | preferences::RESTORE
    | preferences::OPTIONS
    | config::SETTINGS
    | WM_DROPFILES
    | WM_SIZE
    | WM_TIMER
    | READY
    | FRAME
    | WM_APP
    | FILTER
    | WM_PAINT
    | WM_VSCROLL
    | WM_MOUSEWHEEL
    | WM_KEYDOWN
    | WM_SETTINGCHANGE
    | WM_CTLCOLOREDIT => {}
    _ => return DefWindowProcW(hwnd, msg, wp, lp),
  }
  APP.with(|app| {
    let Ok(mut state) = app.try_borrow_mut() else {
      return DefWindowProcW(hwnd, msg, wp, lp);
    };
    let Some(win) = state.as_mut() else {
      return DefWindowProcW(hwnd, msg, wp, lp);
    };
    let dpi = win.dpi;
    let logical = |x: i32| x * 96 / dpi;
    let rail = settings::rail();
    let lp = if rail > 0
      && matches!(
        msg,
        WM_LBUTTONDOWN | WM_LBUTTONUP | WM_LBUTTONDBLCLK | WM_MOUSEMOVE
      ) {
      let x = lp as i16 as i32 - scale(rail, win.dpi);
      if x < 0 && msg == WM_LBUTTONDOWN {
        let y = logical((lp >> 16) as i16 as i32);
        if (38..38 + 38 * settings::PAGES.len() as i32).contains(&y) {
          win.switch_page(hwnd, settings::PAGES[((y - 38) / 38) as usize])
        }
        return 0;
      }
      (lp & !65535) | (x as u16 as isize)
    } else {
      lp
    };
    if matches!(msg, WM_LBUTTONDOWN | WM_LBUTTONUP | WM_MOUSEMOVE) {
      let x = logical(lp as i16 as i32);
      let y = logical((lp >> 16) as i16 as i32);
      if win.scroll_mouse(hwnd, msg, x, y) {
        return 0;
      }
      if msg == WM_LBUTTONDOWN && y >= win.layout.height - FOOT {
        match win.layout.width - x {
          146..=173 => win.perf_action(hwnd, 6),
          174..=326 => win.interval_menu(hwnd),
          _ => {}
        }
        return 0;
      }
      if msg == WM_LBUTTONDOWN && (TITLE_BAR..STRIP).contains(&y) && win.simple_page() {
        match win.layout.width - x {
          13..=45 => win.page_menu(hwnd),
          53..=85 => {
            win.switch_page(hwnd, "Processes");
            tools::command(hwnd, win, 23);
            return 0;
          }
          _ => {}
        }
      }
    }
    match msg {
      settings::ACTION => win.preference_action(hwnd, wp, lp),
      preferences::OPTIONS if wp < settings::PAGES.len() => {
        SetFocus(hwnd);
        win.switch_page(hwnd, settings::PAGES[wp])
      }
      preferences::RESTORE => {
        KillTimer(hwnd, 9);
        if settings::pref(preferences::REOPEN) != 0 {
          win.switch_page(hwnd, settings::start_page())
        }
        PostMessageW(hwnd, WM_SIZE, 0, 0);
        win.tick()
      }
      WM_TIMER if wp == 9 => {
        if settings::current_tray().is_null() {
          PostMessageW(hwnd, WM_CLOSE, 1, 0);
        } else if IsWindowVisible(hwnd) != 0 {
          KillTimer(hwnd, 9);
          PostMessageW(hwnd, WM_SIZE, 0, 0);
        }
      }
      WM_VSCROLL if win.options.is_some() => win.preference_scroll(hwnd, (wp & 65535) as i32, 0),
      WM_MOUSEWHEEL if win.options.is_some() => {
        win.preference_scroll(hwnd, -1, if (wp >> 16) as i16 > 0 { -3 } else { 3 })
      }
      WM_MOUSEMOVE | WM_LBUTTONUP | WM_LBUTTONDBLCLK | WM_CONTEXTMENU | WM_MOUSEHWHEEL
      | WM_KEYDOWN
        if win.options.is_some() => {}
      config::SETTINGS => win.switch_page(hwnd, "Components"),
      WM_SIZE if wp == SIZE_MINIMIZED as usize => {
        KillTimer(hwnd, 1);
        let _ = win.request.try_send(Request::Pause);
      }
      WM_SIZE => {
        win.resize(hwnd);
        win.restart_timer(hwnd);
      }
      WM_TIMER if wp == 2 => {
        KillTimer(hwnd, 2);
        tools::pick(win);
        win.resize(hwnd);
      }
      WM_TIMER if IsIconic(hwnd) == 0 => {
        if win.busy {
          win.receive(hwnd);
        }
        let paused = win.view.browser.paused;
        if win.timeline.as_ref().map_or(!paused, |p| {
          p.pending || !paused && (p.result.recording || p.result.watch.on)
        }) {
          win.tick();
        }
      }
      WM_DROPFILES => {
        win.switch_page(hwnd, "Processes");
        tools::drop_files(hwnd, wp, &win.view);
      }
      WM_MOUSEMOVE | WM_LBUTTONUP | WM_LBUTTONDBLCLK | WM_CONTEXTMENU | WM_MOUSEWHEEL
      | WM_MOUSEHWHEEL | WM_KEYDOWN
        if win.about.is_some() =>
      {
        if msg == WM_KEYDOWN {
          let p = win.about.as_mut().unwrap();
          match wp as u16 {
            VK_UP => p.step(-1),
            VK_DOWN => p.step(1),
            VK_SPACE | VK_RETURN => win.about_action(hwnd, None),
            VK_ESCAPE => win.switch_page(hwnd, "Processes"),
            _ => return 0,
          }
          win.update(hwnd);
        }
      }
      WM_MOUSEMOVE | WM_LBUTTONUP | WM_LBUTTONDBLCLK | WM_CONTEXTMENU | WM_MOUSEWHEEL
      | WM_MOUSEHWHEEL | WM_KEYDOWN
        if win.components.is_some() =>
      {
        let p = win.components.as_mut().unwrap();
        let l = win.layout;
        let mut section = p.section;
        if msg == WM_MOUSEWHEEL {
          let delta = if (wp >> 16) as i16 > 0 { -3 } else { 3 };
          p.first = p
            .first
            .saturating_add_signed(delta)
            .min(p.rows.len().saturating_sub(components::Page::slots(l)));
          p.focus = p.first
        } else if msg == WM_KEYDOWN {
          match wp as u16 {
            VK_LEFT => section = section.saturating_sub(1),
            VK_RIGHT => section = (section + 1).min(4),
            VK_UP => p.scroll(l, -1),
            VK_DOWN => p.scroll(l, 1),
            VK_NEXT => p.scroll(l, components::Page::slots(l) as isize),
            VK_PRIOR => p.scroll(l, -(components::Page::slots(l) as isize)),
            VK_SPACE | VK_RETURN => p.change(hwnd),
            VK_ESCAPE => win.switch_page(hwnd, "Processes"),
            _ => return 0,
          }
        } else {
          return 0;
        }
        win.component_section(hwnd, section);
      }
      WM_MOUSEMOVE | WM_LBUTTONUP | WM_LBUTTONDBLCLK | WM_CONTEXTMENU | WM_MOUSEWHEEL
      | WM_MOUSEHWHEEL | WM_KEYDOWN
        if win.timeline.is_some() =>
      {
        win.history_input(hwnd, msg, wp, lp)
      }
      WM_CONTEXTMENU if win.connection.is_some() => {
        let mut pt = POINT {
          x: lp as i16 as i32,
          y: (lp >> 16) as i16 as i32,
        };
        if lp == -1 {
          win.connection_action(hwnd, 5);
        } else {
          ScreenToClient(hwnd, &mut pt);
          win.connection_click(hwnd, logical(pt.x) - rail, logical(pt.y), true, false);
        }
      }
      WM_LBUTTONDBLCLK if win.connection.is_some() => win.connection_click(
        hwnd,
        logical(lp as i16 as i32),
        logical((lp >> 16) as i16 as i32),
        false,
        true,
      ),
      WM_LBUTTONUP if win.connection.is_some() => {
        let p = win.connection.as_mut().unwrap();
        if let Some((col, start, width)) = p.drag.take() {
          ReleaseCapture();
          let change = logical(lp as i16 as i32) - start;
          if change.abs() >= 3 {
            p.widths[col] = (width + change).clamp(52, 900);
            p.hints_dirty = true;
            p.save();
            win.update(hwnd);
          }
        }
      }
      WM_VSCROLL if win.connection.is_some() => win.connection_scroll(hwnd, (wp & 65535) as i32, 0),
      WM_MOUSEHWHEEL if win.connection.is_some() => {}
      WM_MOUSEWHEEL if win.connection.is_some() => {
        win.wheel += (wp >> 16) as i16 as i32;
        let step = win.wheel / 120;
        win.wheel %= 120;
        win.connection_scroll(hwnd, -1, -3 * step as isize);
      }
      WM_KEYDOWN if win.connection.is_some() => {
        let ctrl = GetKeyState(VK_CONTROL as i32) < 0;
        match wp as u16 {
          VK_C if ctrl => win.connection_action(hwnd, 10),
          VK_F2 => win.connection_action(hwnd, 12),
          VK_RETURN => {
            let p = win.connection.as_mut().unwrap();
            if p.selected.is_some_and(|i| p.visible[i].count > 1) {
              p.toggle(win.layout);
              win.update(hwnd)
            } else {
              win.connection_action(hwnd, 4)
            }
          }
          VK_DELETE => win.connection_action(hwnd, 6),
          VK_SPACE => win.perf_action(hwnd, 6),
          VK_F5 => win.connection_action(hwnd, 9),
          VK_ESCAPE => win.connection_action(hwnd, 37),
          code if !ctrl => {
            win.connection.as_mut().unwrap().navigate(code, win.layout);
            win.update(hwnd);
          }
          _ => {}
        }
      }
      WM_CONTEXTMENU if win.startup.is_some() => {
        let mut pt = POINT {
          x: lp as i16 as i32,
          y: (lp >> 16) as i16 as i32,
        };
        if lp == -1 {
          win.startup_action(hwnd, 2);
        } else {
          ScreenToClient(hwnd, &mut pt);
          win.startup_click(hwnd, logical(pt.x) - rail, logical(pt.y), true, false);
        }
      }
      WM_LBUTTONDBLCLK if win.startup.is_some() => win.startup_click(
        hwnd,
        logical(lp as i16 as i32),
        logical((lp >> 16) as i16 as i32),
        false,
        true,
      ),
      WM_LBUTTONUP if win.startup.is_some() => {
        let p = win.startup.as_mut().unwrap();
        if let Some((col, start, width)) = p.drag.take() {
          ReleaseCapture();
          let change = logical(lp as i16 as i32) - start;
          if change.abs() >= 3 {
            p.widths[col] = (width + change).clamp(52, 900);
            p.hints_dirty = true;
            p.save();
            win.update(hwnd);
          }
        }
      }
      WM_VSCROLL if win.startup.is_some() => win.startup_scroll(hwnd, (wp & 65535) as i32, 0),
      WM_MOUSEHWHEEL if win.startup.is_some() => {}
      WM_MOUSEWHEEL if win.startup.is_some() => {
        win.wheel += (wp >> 16) as i16 as i32;
        let step = win.wheel / 120;
        win.wheel %= 120;
        win.startup_scroll(hwnd, -1, -3 * step as isize);
      }
      WM_KEYDOWN if win.startup.is_some() => {
        let ctrl = GetKeyState(VK_CONTROL as i32) < 0;
        match wp as u16 {
          VK_C if ctrl => win.startup_action(hwnd, 7),
          VK_RETURN => win.startup_action(hwnd, 1),
          VK_DELETE => win.startup_action(hwnd, 14),
          VK_SPACE => win.perf_action(hwnd, 6),
          VK_F5 => win.startup_action(hwnd, 9),
          VK_ESCAPE => win.startup_action(hwnd, 37),
          code if !ctrl => {
            win.startup.as_mut().unwrap().navigate(code, win.layout);
            win.update(hwnd);
          }
          _ => {}
        }
      }
      WM_CONTEXTMENU if win.services.is_some() => {
        let mut pt = POINT {
          x: lp as i16 as i32,
          y: (lp >> 16) as i16 as i32,
        };
        if lp == -1 {
          win.service_action(hwnd, 5);
        } else {
          ScreenToClient(hwnd, &mut pt);
          win.service_click(hwnd, logical(pt.x) - rail, logical(pt.y), true, false);
        }
      }
      WM_LBUTTONDBLCLK if win.services.is_some() => win.service_click(
        hwnd,
        logical(lp as i16 as i32),
        logical((lp >> 16) as i16 as i32),
        false,
        true,
      ),
      WM_LBUTTONUP if win.services.is_some() => {
        let p = win.services.as_mut().unwrap();
        if let Some((col, start, width)) = p.drag.take() {
          ReleaseCapture();
          let change = logical(lp as i16 as i32) - start;
          if change.abs() >= 3 {
            p.widths[col] = (width + change).clamp(52, 900);
            p.hints_dirty = true;
            p.save();
            win.update(hwnd);
          }
        }
      }
      WM_VSCROLL if win.services.is_some() => win.service_scroll(hwnd, (wp & 65535) as i32, 0),
      WM_MOUSEHWHEEL if win.services.is_some() => {}
      WM_MOUSEWHEEL if win.services.is_some() => {
        win.wheel += (wp >> 16) as i16 as i32;
        let step = win.wheel / 120;
        win.wheel %= 120;
        win.service_scroll(hwnd, -1, -3 * step as isize);
      }
      WM_KEYDOWN if win.services.is_some() => {
        let ctrl = GetKeyState(VK_CONTROL as i32) < 0;
        match wp as u16 {
          VK_C if ctrl => win.service_action(hwnd, 7),
          VK_RETURN => win.service_action(hwnd, 4),
          VK_DELETE => win.service_action(hwnd, 14),
          VK_SPACE => win.perf_action(hwnd, 6),
          VK_F5 => win.service_action(hwnd, 9),
          VK_ESCAPE => win.service_action(hwnd, 37),
          code if !ctrl => {
            win.services.as_mut().unwrap().navigate(code, win.layout);
            win.update(hwnd);
          }
          _ => {}
        }
      }
      WM_MOUSEMOVE if win.page.is_some() => {
        let x = logical(lp as i16 as i32);
        let y = logical((lp >> 16) as i16 as i32);
        let p = win.page.as_mut().unwrap();
        let hover = p.point(x, y);
        if p.hover != hover {
          p.hover = hover;
          win.update(hwnd);
        }
      }
      WM_CONTEXTMENU if win.page.is_some() => {
        let mut pt = POINT {
          x: lp as i16 as i32,
          y: (lp >> 16) as i16 as i32,
        };
        ScreenToClient(hwnd, &mut pt);
        let cmd = win.page.as_mut().unwrap().click(
          hwnd,
          win.layout,
          logical(pt.x) - rail,
          logical(pt.y),
          true,
        );
        win.perf_action(hwnd, cmd);
      }
      OWNER => {
        if win.view.poll_owners() {
          SetWindowTextW(win.edit, w!(""));
          win.resize(hwnd);
        }
      }
      WM_CONTEXTMENU => {
        let mut pt = POINT {
          x: lp as i16 as i32,
          y: (lp >> 16) as i16 as i32,
        };
        ScreenToClient(hwnd, &mut pt);
        let y = logical(pt.y);
        let x = logical(pt.x) - rail;
        let index = (win.view.first + (y - win.layout.top()) / ROW) as usize;
        if y >= win.layout.top() && x < win.layout.end && y < win.layout.height - FOOT {
          match win.view.rows.get(index).copied() {
            Some(Row::App(i) | Row::Group(i)) => {
              let g = &win.view.browser.groups[i];
              win.view.browser.marks = g
                .members
                .iter()
                .map(|&n| win.view.sample.rows[n].key())
                .collect();
              win.view.selected = g.members.first().map(|&n| win.view.sample.rows[n].key());
              win.update(hwnd);
            }
            None => return 0,
            _ => {}
          }
        }
        if y >= win.layout.top()
          && x < win.layout.end
          && win
            .view
            .rows
            .get(index)
            .and_then(|r| r.index())
            .is_some_and(|i| {
              !win
                .view
                .browser
                .marks
                .contains(&win.view.sample.rows[i].key())
            })
        {
          win.view.selected = None;
          win.view.select(index, false, false);
        }
        tools::menu(
          hwnd,
          win,
          if (win.layout.header()..win.layout.top()).contains(&y) {
            2
          } else {
            1
          },
        );
      }
      READY => win.receive(hwnd),
      FRAME => win.record(hwnd),
      WM_APP => {
        win.view.hidden = !win.view.hidden;
        win.resize(hwnd);
      }
      FILTER => {
        let mut buf = vec![0u16; GetWindowTextLengthW(win.edit) as usize + 1];
        let len = GetWindowTextW(win.edit, buf.as_mut_ptr(), buf.len() as i32);
        let text = String::from_utf16_lossy(&buf[..len as usize]);
        if let Some(p) = &mut win.options {
          p.filter(text);
          win.preferences_layout(hwnd);
          return 0;
        }
        if win.about.is_some() {
          return 0;
        }
        if let Some(p) = &mut win.components {
          p.query = text;
          p.rebuild();
          win.update(hwnd);
          return 0;
        }
        if let Some(p) = &mut win.timeline {
          if p.prompt == 0 && p.search != text {
            p.search = text;
            p.first = 0;
            p.rebuild();
            win.update(hwnd);
          }
          return 0;
        }
        if let Some(p) = &mut win.connection {
          if p.editing.is_some() || p.query == text {
            return 0;
          }
          p.query = text;
          p.first = 0;
          p.rebuild(win.layout);
          win.update(hwnd);
          return 0;
        }
        if let Some(p) = &mut win.startup {
          if p.query == text {
            return 0;
          }
          p.query = text;
          p.first = 0;
          p.rebuild(win.layout);
          win.update(hwnd);
          return 0;
        }
        if let Some(p) = &mut win.services {
          if p.query == text {
            return 0;
          }
          p.query = text;
          p.first = 0;
          p.rebuild(win.layout);
          win.update(hwnd);
          return 0;
        }
        if let Some(p) = &mut win.page {
          let text = text.to_lowercase();
          if p.search == text {
            return 0;
          }
          p.search = text;
          p.first = 0;
          p.offset = 0;
          p.clamp(win.layout);
          win.update(hwnd);
          return 0;
        }
        if win.view.query.is_empty() {
          win.view.browser.saved_scroll = win.view.first;
        }
        if len == 0 && GetFocus() != win.edit {
          ShowWindow(win.edit, SW_HIDE);
        }
        win.view.query = text;
        win.view.first = if win.view.query.is_empty() {
          win.view.browser.saved_scroll
        } else {
          0
        };
        win.view.rebuild();
        win.update(hwnd);
      }
      WM_LBUTTONDOWN => {
        let x = logical(lp as i16 as i32);
        let y = logical((lp >> 16) as i16 as i32);
        let center = win.layout.width / 2;
        if rail == 0 && (TITLE_BAR..STRIP).contains(&y) {
          let mut left = MARGIN;
          for (name, width) in tabs(win.layout.width) {
            if (left..left + width).contains(&x) {
              match name {
                "Processes"
                  if win.page.is_some()
                    || win.services.is_some()
                    || win.startup.is_some()
                    || win.connection.is_some()
                    || win.options.is_some()
                    || win.components.is_some()
                    || win.about.is_some()
                    || win.timeline.is_some() =>
                {
                  win.switch_page(hwnd, "Processes")
                }
                "Processes" => tools::menu(hwnd, win, 0),
                "Performance" | "Services" | "Startup" | "Connections" | "History"
                | "Components" | "Settings" | "About" => win.switch_page(hwnd, name),
                _ => {}
              }
              return 0;
            }
            left += width;
          }
        }
        if y >= TITLE_BAR && win.options.is_some() {
          let (edge, side, _) = settings::Page::bounds(win.layout);
          if inside([edge, STRIP + 4, side, 32], x, y) {
            focus_search(win.edit)
          } else if inside(settings::Page::reset(win.layout), x, y) {
            PostMessageW(hwnd, settings::ACTION, settings::RESET_ALL, 0);
          }
          return 0;
        }
        if y >= TITLE_BAR && win.about.is_some() {
          win.about_click(hwnd, x, y);
          return 0;
        }
        if y >= TITLE_BAR && win.components.is_some() {
          let p = win.components.as_mut().unwrap();
          let mut section = p.section;
          let (edge, side, w) = settings::Page::bounds(win.layout);
          let nav = [edge, components::NAV_TOP, side, 5 * settings::NAV_STEP];
          let left = edge + side + 32;
          if inside(nav, x, y) {
            section = ((y - components::NAV_TOP) / settings::NAV_STEP) as usize
          } else if (left..left + w).contains(&x) && y >= settings::CARDS {
            let index = ((y - settings::CARDS) / settings::CARD) as usize;
            if index < components::Page::slots(win.layout) && index + p.first < p.rows.len() {
              p.focus = index + p.first;
              p.change(hwnd)
            }
          }
          win.component_section(hwnd, section);
          return 0;
        }
        if y >= TITLE_BAR && win.timeline.is_some() {
          win.history_input(hwnd, msg, wp, lp);
          return 0;
        }
        if y >= TITLE_BAR && win.connection.is_some() {
          win.connection_click(hwnd, x, y, false, false);
          return 0;
        }
        if y >= TITLE_BAR && win.startup.is_some() {
          win.startup_click(hwnd, x, y, false, false);
          return 0;
        }
        if y >= TITLE_BAR && win.services.is_some() {
          win.service_click(hwnd, x, y, false, false);
          return 0;
        }
        if y >= TITLE_BAR {
          if let Some(p) = &mut win.page {
            let cmd = p.click(hwnd, win.layout, x, y, false);
            win.perf_action(hwnd, cmd);
            return 0;
          }
        }
        if win.layout.side && (x - win.layout.end - BAR).abs() <= 6 && y >= win.layout.header() {
          win.drag = Some((0, x, true));
          SetCapture(hwnd);
          return 0;
        }
        if (win.layout.header()..win.layout.top()).contains(&y) && x >= MARGIN && x < win.layout.end
        {
          let edge =
            (1..SLOTS).find(|&i| win.layout.widths[i] > 0 && (x - win.layout.column(i)).abs() <= 5);
          let slot = edge
            .or_else(|| (0..SLOTS).find(|&i| x < win.layout.column(i + 1)))
            .unwrap_or(0);
          win.drag = Some((slot, x, edge.is_some()));
          SetCapture(hwnd);
          return 0;
        }
        let right = win.layout.width - x;
        if y < TITLE_BAR {
          if right <= 184 && y < 32 {
            match (right - 1) / 46 {
              0 => {
                PostMessageW(hwnd, WM_CLOSE, 0, 0);
              }
              1 => {
                PostMessageW(
                  hwnd,
                  WM_SYSCOMMAND,
                  if IsZoomed(hwnd) == 0 {
                    SC_MAXIMIZE
                  } else {
                    SC_RESTORE
                  } as usize,
                  0,
                );
              }
              2 => {
                PostMessageW(hwnd, WM_SYSCOMMAND, SC_MINIMIZE as usize, 0);
              }
              _ => {
                win.view.toggle_pin();
                win.update(hwnd);
              }
            }
          } else if (x - center).abs() <= 192 {
            if x > center + 152 {
              SetWindowTextW(win.edit, w!(""));
            }
            focus_search(win.edit);
          }
        } else if y < STRIP {
          match right {
            13..=45 => tools::menu(hwnd, win, 1),
            53..=85 => tools::command(hwnd, win, 23),
            110..=142 => tools::command(hwnd, win, 38),
            150..=182 => tools::command(hwnd, win, 10),
            190..=222 => tools::command(hwnd, win, 11),
            234..=267 => tools::menu(hwnd, win, 2),
            268..=300 => tools::command(hwnd, win, 3),
            301..=333 => tools::command(hwnd, win, 2),
            334..=367 => tools::command(hwnd, win, 1),
            _ => {}
          }
        } else if win.layout.side && x > win.layout.end + BAR {
          let l = win.layout;
          let right = l.width - MARGIN;
          let selected = win.view.selected.is_some();
          let [end, tree] = l.side_buttons();
          let tips = l.header() + TIPS - win.view.side_offset;
          if inside([right - 80, l.header() + 14, 29, 30], x, y) {
            tools::command(hwnd, win, 39);
          } else if inside([right - 51, l.header() + 14, 30, 30], x, y) {
            tools::command(hwnd, win, 38);
          } else if selected && inside(end, x, y) {
            tools::command(hwnd, win, 47);
          } else if selected && inside(tree, x, y) {
            tools::command(hwnd, win, 27);
            tools::command(hwnd, win, 47);
          } else if !selected && (tips..tips + 33).contains(&y) {
            win.view.tips_hidden = !win.view.tips_hidden;
            win.update(hwnd);
          }
        } else {
          let hidden = win.view.hidden;
          win.view.click(win.layout, x, y);
          if hidden != win.view.hidden {
            win.resize(hwnd);
          } else {
            win.update(hwnd);
          }
        }
      }
      WM_LBUTTONUP => {
        if let Some((slot, start, resize)) = win.drag.take() {
          ReleaseCapture();
          let x = logical(lp as i16 as i32);
          let b = &mut win.view.browser;
          if (x - start).abs() < 4 {
            if !resize {
              win.view.click(win.layout, start, win.layout.header());
            }
          } else {
            if resize {
              if slot == 0 {
                b.panel = (win.layout.panel + start - x).clamp(226, 600);
              } else if let Some(id) = b.visible(slot) {
                b.widths
                  .insert(id, (win.layout.widths[slot] + start - x).clamp(60, 520));
              }
            } else if slot > 0 {
              if let Some(to) =
                (1..SLOTS).find(|&i| x < win.layout.column(i + 1) && b.visible(i).is_some())
              {
                if b.columns.is_empty() {
                  b.columns = b.fields().collect();
                }
                let id = b.columns.remove(b.offset + slot - 1);
                b.columns.insert(b.offset + to - 1, id);
              }
            }
            tools::persist(hwnd, b);
          }
          win.resize(hwnd);
        }
      }
      WM_MOUSEHWHEEL | WM_VSCROLL if win.page.is_some() => {}
      WM_MOUSEWHEEL if win.page.is_some() => {
        let mut pt = POINT {
          x: lp as i16 as i32,
          y: (lp >> 16) as i16 as i32,
        };
        ScreenToClient(hwnd, &mut pt);
        win.wheel += (wp >> 16) as i16 as i32;
        let steps = -(win.wheel / 120) as isize;
        win.wheel %= 120;
        let p = win.page.as_mut().unwrap();
        if logical(pt.x) - rail < performance::RAIL {
          p.first = p.first.saturating_add_signed(steps * 2);
        } else {
          p.offset = p.offset.saturating_add_signed(steps * 72);
        }
        p.clamp(win.layout);
        win.update(hwnd);
      }
      WM_KEYDOWN if win.page.is_some() => {
        let p = win.page.as_mut().unwrap();
        let cmd = match wp as u16 {
          VK_C if GetKeyState(VK_CONTROL as i32) < 0 => 5,
          VK_F5 => 7,
          VK_SPACE => 6,
          VK_UP | VK_DOWN => {
            p.step(win.layout, if wp as u16 == VK_UP { -1 } else { 1 });
            0
          }
          VK_PRIOR | VK_NEXT => {
            p.offset =
              p.offset
                .saturating_add_signed(if wp as u16 == VK_PRIOR { -260 } else { 260 });
            p.clamp(win.layout);
            0
          }
          VK_ESCAPE => {
            win.switch_page(hwnd, "Processes");
            return 0;
          }
          _ => return DefWindowProcW(hwnd, msg, wp, lp),
        };
        win.perf_action(hwnd, cmd);
      }
      WM_MOUSEHWHEEL => tools::command(hwnd, win, if (wp >> 16) as i16 > 0 { 32 } else { 31 }),
      WM_VSCROLL => {
        win.scroll((wp & 65535) as i32);
        win.update(hwnd);
      }
      WM_MOUSEWHEEL => {
        if GetKeyState(VK_SHIFT as i32) < 0 {
          tools::command(hwnd, win, if (wp >> 16) as i16 > 0 { 31 } else { 32 });
          return 0;
        }
        let mut point = POINT {
          x: lp as i16 as i32,
          y: (lp >> 16) as i16 as i32,
        };
        ScreenToClient(hwnd, &mut point);
        win.wheel += (wp >> 16) as i16 as i32;
        let lines = win.wheel / 120 * 3;
        win.wheel %= 120;
        if win.layout.side && logical(point.x) - rail >= win.layout.end + BAR {
          let l = win.layout;
          let room = l.side_bottom(win.view.selected.is_some()) - l.header() - TIPS;
          let limit = (win.paint.detail_height - room).max(0);
          win.view.side_offset = (win.view.side_offset - lines * 18).clamp(0, limit);
        } else {
          win.view.first -= lines;
        }
        win.update(hwnd);
      }
      WM_KEYDOWN => {
        let ctrl = GetKeyState(VK_CONTROL as i32) < 0;
        match wp as u16 {
          VK_A if ctrl => tools::command(hwnd, win, 14),
          VK_C if ctrl => tools::command(hwnd, win, 20),
          VK_F5 => win.tick(),
          VK_SPACE => tools::command(hwnd, win, 12),
          VK_UP | VK_DOWN => {
            let shift = GetKeyState(VK_SHIFT as i32) < 0;
            win.view.step(wp as u16 == VK_DOWN, ctrl, shift);
            win.show_cursor(hwnd);
          }
          VK_LEFT | VK_RIGHT => {
            win.view.fold(wp as u16 == VK_RIGHT);
            win.show_cursor(hwnd);
          }
          VK_DELETE => tools::command(hwnd, win, 47),
          VK_N if ctrl => tools::command(hwnd, win, 54),
          _ => {
            let code = match wp as u16 {
              VK_UP => SB_LINEUP,
              VK_DOWN => SB_LINEDOWN,
              VK_PRIOR => SB_PAGEUP,
              VK_NEXT => SB_PAGEDOWN,
              VK_HOME => SB_TOP,
              VK_END => SB_BOTTOM,
              _ => return DefWindowProcW(hwnd, msg, wp, lp),
            };
            win.scroll(code);
            win.update(hwnd);
          }
        }
      }
      WM_SETTINGCHANGE => {
        settings::effects(hwnd);
        win.paint.theme();
        if win.options.is_some() {
          win.preferences_layout(hwnd);
        }
        InvalidateRect(win.edit, null(), 1);
        win.update(hwnd);
      }
      WM_CTLCOLOREDIT => return win.paint.edit(wp as HDC),
      WM_PAINT => {
        let mut ps: PAINTSTRUCT = zeroed();
        let dc = BeginPaint(hwnd, &mut ps);
        let mut client: RECT = zeroed();
        GetClientRect(hwnd, &mut client);
        let tracks = win.tracks();
        win.paint.render(
          (dc, client.right, client.bottom),
          win.layout,
          &win.view,
          &tracks,
          (
            win.page.as_ref(),
            win.timeline.as_ref(),
            win.components.as_ref(),
            win.options.as_ref(),
            win.about.as_ref(),
          ),
          (
            win.services.as_ref(),
            win.startup.as_ref(),
            win.connection.as_ref(),
          ),
        );
        EndPaint(hwnd, &ps);
      }
      _ => {}
    }
    0
  })
}

/// The page and state a new window opens with; WM_CREATE takes them.
type Start = Option<(&'static str, View)>;

/// Show the window once it is drawn. Until then Windows shows it blank.
unsafe fn show_drawn(hwnd: HWND, command: SHOW_WINDOW_CMD) {
  use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_CLOAK};
  let cloak =
    |on: BOOL| DwmSetWindowAttribute(hwnd, DWMWA_CLOAK as u32, (&on as *const BOOL).cast(), 4);
  cloak(1);
  ShowWindow(hwnd, command);
  UpdateWindow(hwnd);
  cloak(0);
}

unsafe fn focus_search(edit: HWND) {
  ShowWindow(edit, SW_SHOWNA);
  SetFocus(edit);
}
pub fn run_native() {
  unsafe {
    let mode = std::env::args().nth(1);
    if matches!(mode.as_deref(), Some("--panel" | "--hover" | "--monitors")) {
      widgets::run(mode.as_deref().unwrap());
      return;
    }
    settings::initialize();
    let Some(guard) = launch::start() else {
      return;
    };
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    let page = match mode.as_deref() {
      Some("--components") => "Components",
      Some("--about") => "About",
      Some("--settings") => "Settings",
      None | Some("--standard") if settings::first_run() => "Welcome",
      _ => settings::start_page(),
    };
    let mut view = View::load();
    if page == "Processes" && view.restart_first() {
      return;
    }
    let mut start: Start = Some((page, view));
    let instance = GetModuleHandleW(null());
    let class = WNDCLASSW {
      style: CS_DBLCLKS,
      lpfnWndProc: Some(window_proc),
      hInstance: instance,
      hIcon: LoadIconW(instance, 1 as _),
      hCursor: LoadCursorW(null_mut(), IDC_ARROW),
      lpszClassName: w!("TrayPulseProcesses"),
      ..zeroed()
    };
    RegisterClassW(&class);
    let (place, maximized) = placement::load();
    let hwnd = CreateWindowExW(
      0,
      class.lpszClassName,
      w!("TrayPulse Toolkit — Processes"),
      WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
      place.left,
      place.top,
      place.right - place.left,
      place.bottom - place.top,
      null_mut(),
      null_mut(),
      instance,
      (&mut start as *mut Start).cast(),
    );
    if !hwnd.is_null() {
      windows_sys::Win32::UI::Shell::DragAcceptFiles(hwnd, 1);
      SetWindowPos(
        hwnd,
        null_mut(),
        0,
        0,
        0,
        0,
        SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
      );
      if maximized {
        show_drawn(hwnd, SW_SHOWMAXIMIZED);
      } else if settings::pref(preferences::MOTION) != 1
        || settings::reduced()
        || AnimateWindow(hwnd, 110, AW_BLEND) == 0
      {
        show_drawn(hwnd, SW_SHOWDEFAULT);
      }
      let edit = GetDlgItem(hwnd, 1);
      let mut msg: MSG = zeroed();
      while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
        if matches!(msg.message, WM_KEYDOWN | WM_SYSKEYDOWN) && settings::key(hwnd, edit, &msg) {
          continue;
        }
        if msg.message == WM_KEYDOWN {
          if matches!(msg.wParam as u16, VK_RETURN | VK_ESCAPE)
            && APP.with(|a| {
              let mut app = a.borrow_mut();
              if let Some(win) = app
                .as_mut()
                .filter(|w| w.connection.as_ref().is_some_and(|p| p.editing.is_some()))
              {
                win.finish_note(hwnd, msg.wParam as u16 == VK_RETURN);
                true
              } else {
                false
              }
            })
          {
            continue;
          }
          if matches!(msg.wParam as u16, VK_RETURN | VK_ESCAPE)
            && APP.with(|a| {
              let mut app = a.borrow_mut();
              if let Some(win) = app
                .as_mut()
                .filter(|w| w.timeline.as_ref().is_some_and(|p| p.prompt != 0))
              {
                win.history_prompt(hwnd, msg.wParam as u16 == VK_RETURN);
                true
              } else {
                false
              }
            })
          {
            continue;
          }
          match msg.wParam as u16 {
            VK_7 if GetKeyState(VK_CONTROL as i32) < 0 => {
              SetFocus(hwnd);
              PostMessageW(hwnd, config::SETTINGS, 0, 0);
              continue;
            }
            VK_F if GetKeyState(VK_CONTROL as i32) < 0 => {
              focus_search(edit);
              SendMessageW(edit, EM_SETSEL, 0, -1);
              continue;
            }
            VK_ESCAPE if msg.hwnd == edit => {
              SetWindowTextW(edit, w!(""));
              SetFocus(hwnd);
              continue;
            }
            VK_DOWN if msg.hwnd == edit => {
              SetFocus(hwnd);
              msg.hwnd = hwnd;
            }
            VK_A..=VK_Z | VK_0..=VK_9
              if msg.hwnd != edit
                && !APP.with(|a| a.borrow().as_ref().is_some_and(|w| w.services.is_some()))
                && GetKeyState(VK_CONTROL as i32) >= 0
                && GetKeyState(VK_MENU as i32) >= 0 =>
            {
              focus_search(edit);
              msg.hwnd = edit;
            }
            VK_TAB => {
              if msg.hwnd == edit {
                SetFocus(hwnd);
              } else {
                focus_search(edit);
              }
              continue;
            }
            _ => {}
          }
        }
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
      }
    }
    APP.with(|a| a.borrow_mut().take());
    drop(guard);
    if settings::restarting() {
      placement::forget();
      launch::reopen();
    }
  }
}

#[cfg(test)]
mod tests {
  use super::{Process, Sample};
  fn sorted(sample: &mut Sample, query: &str, sort: usize, desc: bool) -> [Vec<usize>; 2] {
    let mut v = super::View {
      sample: std::mem::take(sample),
      query: query.into(),
      sort,
      desc,
      ..Default::default()
    };
    v.rebuild();
    let mut groups = [vec![], vec![]];
    for row in v.rows {
      if let super::Row::Item(i, ..) = row {
        groups[usize::from(!v.sample.rows[i].app)].push(i);
      }
    }
    *sample = v.sample;
    groups
  }
  #[test]
  fn tab_bar_fits_before_toolbar() {
    for width in [super::MIN_WIDTH, 1012, 1190, 1280, 1920] {
      let entries = super::tabs(width).collect::<Vec<_>>();
      assert_eq!(entries.len(), 9);
      assert_eq!(entries[0].0, "Processes");
      assert!(super::MARGIN + entries.iter().map(|(_, w)| w).sum::<i32>() <= width - 372);
    }
  }
  #[test]
  fn scroll_handles_follow_the_content() {
    let mut t = super::Track {
      area: [0, 100, 10, 200],
      total: 100,
      page: 20,
      first: 0,
    };
    assert_eq!(t.grip(), Some((100, 40)));
    t.first = 80;
    assert_eq!(t.grip(), Some((260, 40)));
    assert_eq!([t.at(0), t.at(180), t.at(900)], [0, 40, 80]);
    t.total = 20;
    assert_eq!(t.grip(), None);
  }
  /// A window that is never shown, with its first page open.
  unsafe fn hidden(page: &'static str) -> (super::HWND, super::Window) {
    let hwnd = super::CreateWindowExW(
      0,
      super::w!("STATIC"),
      super::null(),
      super::WS_OVERLAPPEDWINDOW,
      0,
      0,
      1280,
      800,
      super::null_mut(),
      super::null_mut(),
      super::null_mut(),
      super::null(),
    );
    let window = super::Window::create(hwnd, page, super::View::default());
    (hwnd, window)
  }
  /// Waits for one reply from the reader thread.
  unsafe fn receive(hwnd: super::HWND, w: &mut super::Window) {
    for _ in 0..500 {
      w.receive(hwnd);
      if !w.busy {
        return;
      }
      std::thread::sleep(std::time::Duration::from_millis(20));
    }
    panic!("no reply");
  }
  /// Waits until the processor chart has this many readings.
  unsafe fn record(hwnd: super::HWND, w: &mut super::Window, count: usize) {
    for _ in 0..500 {
      w.record(hwnd);
      let page = w.page.as_ref().or(w.kept.page.as_ref());
      if page.is_some_and(|p| p.traces.get("cpu").is_some_and(|t| t.len() >= count)) {
        return;
      }
      std::thread::sleep(std::time::Duration::from_millis(20));
    }
    panic!("too few readings");
  }
  #[test]
  fn tabs_open_where_they_were_left_after_a_restart() {
    unsafe {
      let (hwnd, mut w) = hidden("Components");
      w.component_section(hwnd, 3);
      w.switch_page(hwnd, "Settings");
      w.options.as_mut().unwrap().first = 25;
      w.preferences_layout(hwnd);
      let section = w.options.as_ref().unwrap().section();
      assert!(section > Some(1));
      w.switch_page(hwnd, "History");
      w.timeline.as_mut().unwrap().q.watch = true;
      w.update(hwnd);
      w.switch_page(hwnd, "Performance");
      record(hwnd, &mut w, 2);
      let l = w.layout;
      w.page.as_mut().unwrap().step(l, -1);
      w.update(hwnd);
      let place = w.place.clone();
      assert_eq!((place.tab, place.device.as_str()), (1, "*All devices"));
      assert_eq!((place.component, Some(place.section)), (3, section));
      drop(w);
      super::DestroyWindow(hwnd);

      let (hwnd, mut w) = hidden("Processes");
      w.place = place.clone();
      w.kept.page = Some(super::performance::Page::new().at(&place.device));
      for page in ["Components", "Settings", "History", "Performance"] {
        w.switch_page(hwnd, page);
      }
      assert!(w.kept.timeline.as_ref().unwrap().q.watch);
      record(hwnd, &mut w, 1);
      assert!(w.page.as_ref().unwrap().combined);
      assert_eq!(w.place, place);
      drop(w);
      super::DestroyWindow(hwnd);
    }
  }
  #[test]
  fn performance_records_behind_other_tabs_until_paused() {
    unsafe {
      let (hwnd, mut w) = hidden("About");
      record(hwnd, &mut w, 3);
      w.switch_page(hwnd, "Performance");
      assert!(w.page.as_ref().unwrap().traces["cpu"].len() >= 3);
      w.perf_action(hwnd, 6);
      std::thread::sleep(std::time::Duration::from_millis(700));
      w.record(hwnd);
      let count = w.page.as_ref().unwrap().traces["cpu"].len();
      std::thread::sleep(std::time::Duration::from_millis(1300));
      w.record(hwnd);
      assert_eq!(w.page.as_ref().unwrap().traces["cpu"].len(), count);
      w.perf_action(hwnd, 7);
      record(hwnd, &mut w, count + 1);
      super::DestroyWindow(hwnd);
    }
  }
  #[test]
  fn tabs_open_with_what_they_last_showed() {
    unsafe {
      let (hwnd, mut w) = hidden("Services");
      receive(hwnd, &mut w);
      let p = w.services.as_mut().unwrap();
      let count = p.rows.len();
      assert!(count > 5);
      let layout = w.layout;
      p.query = "windows".into();
      p.rebuild(layout);
      p.choose(3, layout);
      p.first = 2;
      let chosen = p.selected.clone();
      w.switch_page(hwnd, "Performance");
      assert!(w.services.is_none());
      record(hwnd, &mut w, 1);
      assert!(!w.page.as_ref().unwrap().devices.is_empty());
      w.switch_page(hwnd, "Services");
      let p = w.services.as_ref().unwrap();
      assert_eq!((p.rows.len(), p.first), (count, 2));
      assert_eq!((&p.selected, p.query.as_str()), (&chosen, "windows"));
      assert_eq!(super::GetWindowTextLengthW(w.edit), 7);
      w.switch_page(hwnd, "Performance");
      assert!(!w.page.as_ref().unwrap().devices.is_empty());
      super::DestroyWindow(hwnd);
    }
  }
  #[test]
  fn every_button_has_a_tooltip_with_name_and_description() {
    unsafe {
      let (hwnd, mut w) = hidden("Processes");
      for page in crate::settings::PAGES {
        w.switch_page(hwnd, page);
        w.layout = super::Layout::new(1280, 800, false);
        w.tooltips(hwnd);
        let foot = w.layout.height - 16;
        let mut points = vec![(1100, 16), (1150, 16), (1200, 16), (1250, 16)];
        points.extend([
          (1030, foot),
          (1120, foot),
          (1200, foot),
          (1211, 64),
          (1251, 64),
        ]);
        for (x, y) in points {
          let px = |v| super::scale(v, w.dpi);
          let (x, y) = (px(x), px(y));
          let hint = w
            .hints
            .iter()
            .find(|([l, t, r, b], _)| (*l..*r).contains(&x) && (*t..*b).contains(&y));
          let text = hint.map(|h| crate::info::string(&h.1)).unwrap_or_default();
          assert_eq!(text.lines().count(), 2, "{page} at {x}, {y}: {text}");
        }
      }
      super::DestroyWindow(hwnd);
    }
  }
  #[test]
  fn filter_and_sort_within_groups() {
    let mut sample = Sample::default();
    for (pid, name, app) in [(21, "Beta", true), (12, "alpha", true), (30, "beta", false)] {
      sample.rows.push(Process {
        pid,
        name: name.into(),
        app,
        ..Default::default()
      });
    }
    assert_eq!(sorted(&mut sample, "", 0, false), [vec![1, 0], vec![2]]);
    assert_eq!(sorted(&mut sample, "2", 1, true), [vec![0], vec![]]);
    assert_eq!(sorted(&mut sample, " BETA ", 0, false), [vec![0], vec![2]]);
  }

  #[test]
  fn chart_history_is_bounded_and_keeps_the_latest_sample() {
    let mut view = super::View::default();
    for i in 0..65 {
      view.refresh(Some(Sample {
        values: [Some(i as f64); 5],
        ..Default::default()
      }));
    }
    assert_eq!(view.history.len(), 60);
    assert_eq!(view.history.front().unwrap()[0], Some(5.));
    assert_eq!(view.history.back().unwrap()[0], Some(64.));
  }

  #[test]
  fn header_clicks_use_the_visible_columns_with_or_without_details() {
    let mut view = super::View::default();
    for hidden in [false, true] {
      let layout = super::Layout::new(1180, 680, hidden);
      view.click(layout, layout.column(3) + 10, super::HEADER + 5);
      assert_eq!(view.sort, 3);
      assert!(view.desc);
      view.click(layout, layout.column(3) + 10, super::HEADER + 5);
      assert!(!view.desc);
    }
  }

  #[test]
  fn group_totals_survive_collapse_and_selection_expires_on_pid_reuse() {
    let mut view = super::View::default();
    let sample = |started| Sample {
      rows: vec![Process {
        pid: 7,
        started,
        app: true,
        memory: 500.,
        ..Default::default()
      }],
      ..Default::default()
    };
    view.refresh(Some(sample(1)));
    let layout = super::Layout::new(1100, 650, false);
    view.click(layout, 40, super::TOP + 1);
    assert_eq!(view.rows.len(), 1);
    assert_eq!(view.sums[0][3], 500.);
    view.selected = Some((7, 1));
    view.refresh(Some(sample(2)));
    assert!(view.selected.is_none());
  }
}
