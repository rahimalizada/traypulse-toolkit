#![windows_subsystem = "windows"]

mod browser;
mod draw;
mod info;
mod tools;
use browser::{Browser, Row, LABELS, MODES};
mod sample;

use sample::{Monitor, Process, Sample};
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

const READY: u32 = WM_APP + 1;
const OWNER: u32 = WM_APP + 3;
const MORE_OWNERS: u32 = OWNER + 1;
const FILTER: u32 = WM_APP + 2;
const HEADER: i32 = 171;
const TOP: i32 = 213;
const ROW: i32 = 29;
const FOOT: i32 = 27;
const PANEL: i32 = 248;
const MARGIN: i32 = 11;
const BAR: i32 = 16;
const WIDTH: [i32; 7] = [0, 64, 68, 96, 92, 92, 64];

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
struct View {
  browser: Browser,
  sample: Sample,
  history: VecDeque<[Option<f64>; 5]>,
  tracked: Option<browser::Key>,
  trend: VecDeque<[f64; 2]>,
  query: String,
  sort: usize,
  desc: bool,

  rows: Vec<Row>,
  counts: [usize; 3],
  sums: [[f64; 7]; 3],
  selected: Option<(u32, i64)>,

  processor: String,
  first: i32,
  side_offset: i32,
  hidden: bool,
  failed: bool,
}

impl View {
  fn refresh(&mut self, sample: Option<Sample>) {
    self.failed = sample.is_none();
    if let Some(sample) = sample {
      if self.history.len() == 60 {
        self.history.pop_front();
      }
      self.history.push_back(sample.values);
      self.browser.observe(&sample);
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

  fn selection(&self) -> Option<&Process> {
    let key = self.selected?;
    self.sample.rows.iter().find(|p| (p.pid, p.started) == key)
  }

  fn click(&mut self, layout: Layout, x: i32, y: i32) {
    if x < MARGIN || x >= layout.end {
      return;
    }
    if (HEADER..TOP).contains(&y) {
      let index = (0..7).find(|&i| x < layout.column(i + 1)).unwrap_or(6);
      let Some(index) = self.browser.visible(index) else {
        return;
      };
      self.browser.hold.clear();
      self.desc = if index == self.sort {
        !self.desc
      } else {
        index >= 2
      };
      self.sort = index;
      self.first = 0;
      self.rebuild();
    } else if (TOP..layout.height - FOOT).contains(&y) {
      match self
        .rows
        .get((self.first + (y - TOP) / ROW) as usize)
        .copied()
      {
        Some(Row::Group(i)) => {
          let g = &self.browser.groups[i];
          if unsafe { GetKeyState(VK_CONTROL as i32) } < 0 {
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
        Some(Row::Item(i, depth, child)) if x < MARGIN + 34 + (depth as i32 * 14).min(90) => {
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
        Some(_) => {
          self.select(
            (self.first + (y - TOP) / ROW) as usize,
            unsafe { GetKeyState(VK_CONTROL as i32) } < 0,
            unsafe { GetKeyState(VK_SHIFT as i32) } < 0,
          );
        }
        None => {}
      }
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
  widths: [i32; 7],
}

impl Layout {
  fn new(width: i32, height: i32, hidden: bool) -> Self {
    let side = width >= 1010 && !hidden;
    Self {
      width,
      height,
      side,
      panel: PANEL,
      widths: WIDTH,
      end: width - MARGIN - BAR - if side { PANEL } else { 0 },
    }
  }
  fn configure(&mut self, b: &Browser) {
    if self.side && b.panel > 0 {
      self.panel = b.panel.clamp(226, (self.width - 755).max(226));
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
        _ => ((LABELS[field].len() as i32) * 7 + 30).max(96),
      };
      let width = b.widths.get(&field).copied().unwrap_or(auto);
      *cell = if space >= 58 { width.min(space) } else { 0 };
      space -= *cell;
    }
  }
  fn page(self) -> i32 {
    ((self.height - TOP - FOOT) / ROW).max(1)
  }
  fn column(self, i: usize) -> i32 {
    if i == 0 {
      MARGIN
    } else {
      self.end - self.widths[i..].iter().sum::<i32>()
    }
  }
}

fn scale(n: i32, dpi: i32) -> i32 {
  (n * dpi + 48) / 96
}

// One request at a time keeps slow performance counters off the message loop.
struct Window {
  edit: HWND,
  button: HWND,
  bar: HWND,
  dpi: i32,
  layout: Layout,
  view: View,
  paint: draw::Painter,
  request: SyncSender<u64>,
  reply: Receiver<Option<Sample>>,
  busy: bool,
  wheel: i32,
  drag: Option<(usize, i32, bool)>,
}

impl Window {
  unsafe fn create(hwnd: HWND) -> Self {
    let child = |class, title, style, id: usize| {
      CreateWindowExW(
        0,
        class,
        title,
        WS_CHILD | WS_VISIBLE | style,
        0,
        0,
        0,
        0,
        hwnd,
        id as HMENU,
        GetModuleHandleW(null()),
        null(),
      )
    };
    let edit = child(w!("EDIT"), null(), ES_AUTOHSCROLL as u32, 1);
    let button = child(w!("BUTTON"), w!("Hide details"), BS_PUSHBUTTON as u32, 2);
    let bar = child(w!("SCROLLBAR"), null(), SBS_VERT as u32, 3);
    let (request, requests) = sync_channel(1);
    let (results, reply) = sync_channel(1);
    let target = hwnd as usize;
    std::thread::spawn(move || {
      let mut monitor = Monitor::new();
      while let Ok(mask) = requests.recv() {
        if results.send(monitor.sample(mask)).is_err() {
          break;
        }
        PostMessageW(target as HWND, READY, 0, 0);
      }
    });
    let dpi = GetDpiForWindow(hwnd) as i32;
    let mut window = Self {
      edit,
      button,
      bar,
      dpi,
      layout: Layout::default(),
      view: View {
        processor: sample::processor_name(),
        browser: tools::load(),
        ..Default::default()
      },
      paint: draw::Painter::new(dpi),
      request,
      reply,
      busy: false,
      wheel: 0,
      drag: None,
    };
    window.resize(hwnd);
    SetTimer(hwnd, 1, 1000, None);
    window.tick();
    window
  }

  fn tick(&mut self) {
    if !self.busy {
      self.busy = self
        .request
        .try_send(
          self
            .view
            .browser
            .fields()
            .filter(|&n| n < 64)
            .fold(0, |mask, n| mask | (1u64 << n)),
        )
        .is_ok();
    }
  }

  unsafe fn resize(&mut self, hwnd: HWND) {
    let mut rect: RECT = zeroed();
    GetClientRect(hwnd, &mut rect);
    let dpi = GetDpiForWindow(hwnd) as i32;
    if dpi != self.dpi {
      self.dpi = dpi;
      self.paint = draw::Painter::new(dpi);
    }
    let px = |v| scale(v, dpi);
    let mut l = Layout::new(
      rect.right * 96 / dpi,
      rect.bottom * 96 / dpi,
      self.view.hidden,
    );
    l.configure(&self.view.browser);
    self.layout = l;
    self.paint.resize(rect.right);
    for control in [self.edit, self.button] {
      SendMessageW(control, WM_SETFONT, self.paint.font() as usize, 1);
    }
    MoveWindow(self.edit, px(l.width / 2 - 162), px(19), px(275), px(20), 1);
    MoveWindow(self.button, px(l.width - 125), px(11), px(114), px(32), 1);
    ShowWindow(
      self.button,
      if l.width >= 1010 { SW_SHOWNA } else { SW_HIDE },
    );
    SetWindowTextW(
      self.button,
      if l.side {
        w!("Hide details")
      } else {
        w!("Show details")
      },
    );
    MoveWindow(
      self.bar,
      px(l.end),
      px(TOP),
      px(BAR),
      px((l.height - TOP - FOOT).max(0)),
      1,
    );
    self.update(hwnd);
  }

  unsafe fn update(&mut self, hwnd: HWND) {
    let page = self.layout.page();
    let count = self.view.rows.len() as i32;
    self.view.first = self.view.first.clamp(0, (count - page).max(0));
    let info = SCROLLINFO {
      cbSize: size_of::<SCROLLINFO>() as u32,
      fMask: SIF_PAGE | SIF_RANGE | SIF_POS | SIF_DISABLENOSCROLL,
      nMax: (count - 1).max(0),
      nPage: page as u32,
      nPos: self.view.first,
      ..zeroed()
    };
    SendMessageW(self.bar, SBM_SETSCROLLINFO, 1, &info as *const _ as isize);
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
      SB_THUMBTRACK | SB_THUMBPOSITION => {
        let mut info = SCROLLINFO {
          cbSize: size_of::<SCROLLINFO>() as u32,
          fMask: SIF_TRACKPOS,
          ..zeroed()
        };
        SendMessageW(self.bar, SBM_GETSCROLLINFO, 0, &mut info as *mut _ as isize);
        info.nTrackPos
      }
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
    WM_CREATE => {
      let window = Window::create(hwnd);
      APP.with(|a| *a.borrow_mut() = Some(window));
      return 0;
    }
    WM_DESTROY => {
      KillTimer(hwnd, 1);
      APP.with(|a| {
        if let Ok(mut state) = a.try_borrow_mut() {
          state.take();
        }
      });
      PostQuitMessage(0);
      return 0;
    }
    WM_ERASEBKGND => return 1,
    WM_GETMINMAXINFO => {
      let dpi = GetDpiForWindow(hwnd) as i32;
      (*(lp as *mut MINMAXINFO)).ptMinTrackSize = POINT {
        x: scale(850, dpi),
        y: scale(500, dpi),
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
    WM_COMMAND if (wp >> 16) as u32 == EN_CHANGE => {
      PostMessageW(hwnd, FILTER, 0, 0);
      return 0;
    }
    WM_COMMAND if wp == 2 => {
      PostMessageW(hwnd, WM_APP, 0, 0);
      return 0;
    }
    WM_LBUTTONDOWN => {
      SetFocus(hwnd);
    }
    OWNER | MORE_OWNERS | WM_LBUTTONUP | WM_MOUSEHWHEEL | WM_CONTEXTMENU | WM_DROPFILES
    | WM_SIZE | WM_TIMER | READY | WM_APP | FILTER | WM_PAINT | WM_VSCROLL | WM_MOUSEWHEEL
    | WM_KEYDOWN | WM_SETTINGCHANGE | WM_CTLCOLOREDIT => {}
    _ => return DefWindowProcW(hwnd, msg, wp, lp),
  }
  APP.with(|app| {
    let Ok(mut state) = app.try_borrow_mut() else {
      return DefWindowProcW(hwnd, msg, wp, lp);
    };
    let Some(win) = state.as_mut() else {
      return DefWindowProcW(hwnd, msg, wp, lp);
    };
    let logical = |x: i32| x * 96 / win.dpi;
    match msg {
      WM_SIZE if wp == SIZE_MINIMIZED as usize => {
        KillTimer(hwnd, 1);
      }
      WM_SIZE => {
        win.resize(hwnd);
        SetTimer(hwnd, 1, tools::PACE[win.view.browser.interval], None);
      }
      WM_TIMER if wp == 2 => {
        KillTimer(hwnd, 2);
        tools::pick(win);
        win.resize(hwnd);
      }
      WM_TIMER if IsIconic(hwnd) == 0 => {
        if win.busy {
          if let Ok(sample) = win.reply.try_recv() {
            win.busy = false;
            win.view.refresh(sample);
            win.update(hwnd);
          }
        }
        if !win.view.browser.paused {
          win.tick();
        }
      }
      WM_DROPFILES => tools::drop_files(hwnd, wp),
      OWNER | MORE_OWNERS => {
        tools::owner(win, (wp as u32, lp as i64), msg == OWNER);
        win.resize(hwnd);
      }
      WM_CONTEXTMENU => {
        let mut pt = POINT {
          x: lp as i16 as i32,
          y: (lp >> 16) as i16 as i32,
        };
        ScreenToClient(hwnd, &mut pt);
        let y = logical(pt.y);
        let x = logical(pt.x);
        let index = (win.view.first + (y - TOP) / ROW) as usize;
        if y >= TOP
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
        tools::menu(hwnd, win, if (HEADER..TOP).contains(&y) { 2 } else { 1 });
      }
      READY => {
        if let Ok(sample) = win.reply.try_recv() {
          win.busy = false;
          win.view.refresh(sample);
          win.update(hwnd);
        }
      }
      WM_APP => {
        win.view.hidden = !win.view.hidden;
        win.resize(hwnd);
      }
      FILTER => {
        let mut buf = vec![0u16; GetWindowTextLengthW(win.edit) as usize + 1];
        let len = GetWindowTextW(win.edit, buf.as_mut_ptr(), buf.len() as i32);
        if win.view.query.is_empty() {
          win.view.browser.saved_scroll = win.view.first;
        }
        win.view.query = String::from_utf16_lossy(&buf[..len as usize]);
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
        if win.layout.side && (x - win.layout.end - BAR).abs() <= 6 && y >= HEADER {
          win.drag = Some((0, x, true));
          SetCapture(hwnd);
          return 0;
        }
        if (HEADER..TOP).contains(&y) && x >= MARGIN && x < win.layout.end {
          let edge =
            (1..7).find(|&i| win.layout.widths[i] > 0 && (x - win.layout.column(i)).abs() <= 5);
          let slot = edge
            .or_else(|| (0..7).find(|&i| x < win.layout.column(i + 1)))
            .unwrap_or(0);
          win.drag = Some((slot, x, edge.is_some()));
          SetCapture(hwnd);
          return 0;
        }
        if y < 50 && (x < 170 || x > win.layout.width - 218) {
          tools::menu(
            hwnd,
            win,
            if x < 100 {
              0
            } else if x < 170 {
              1
            } else {
              2
            },
          );
        } else if (10..44).contains(&y) && (center - 175..center + 175).contains(&x) {
          if x > center + 114 {
            SetWindowTextW(win.edit, w!(""));
          }
          SetFocus(win.edit);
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
              win.view.click(win.layout, start, HEADER);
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
                (1..7).find(|&i| x < win.layout.column(i + 1) && b.visible(i).is_some())
              {
                if b.columns.is_empty() {
                  b.columns = (1..7).collect();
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
        if win.layout.side && logical(point.x) >= win.layout.end + BAR {
          let limit = (win.paint.detail_height - (win.layout.height - HEADER - FOOT)).max(0);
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
            let v = &mut win.view;
            let pos = v.rows.iter().position(|r| {
              r.index()
                .is_some_and(|i| Some(v.sample.rows[i].key()) == v.selected)
            });
            let next = if wp as u16 == VK_DOWN {
              (pos.map_or(0, |n| n + 1)..v.rows.len()).find(|&n| v.rows[n].index().is_some())
            } else {
              (0..pos.unwrap_or(v.rows.len()))
                .rev()
                .find(|&n| v.rows[n].index().is_some())
            };
            if let Some(n) = next {
              v.select(n, ctrl, GetKeyState(VK_SHIFT as i32) < 0);
              v.first = v
                .first
                .clamp((n as i32 - win.layout.page() + 1).max(0), n as i32);
              win.update(hwnd);
            }
          }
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
        win.paint.theme();
        InvalidateRect(win.edit, null(), 1);
        win.update(hwnd);
      }
      WM_CTLCOLOREDIT => return win.paint.edit(wp as HDC),
      WM_PAINT => {
        let mut ps: PAINTSTRUCT = zeroed();
        let dc = BeginPaint(hwnd, &mut ps);
        win.paint.render(dc, win.layout, &win.view);
        EndPaint(hwnd, &ps);
      }
      _ => {}
    }
    0
  })
}

fn main() {
  unsafe {
    let mutex = CreateMutexW(null(), 0, w!("Local\\TrayPulseProcesses"));
    if mutex.is_null() || GetLastError() == ERROR_ALREADY_EXISTS {
      return;
    }
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    let instance = GetModuleHandleW(null());
    let class = WNDCLASSW {
      lpfnWndProc: Some(window_proc),
      hInstance: instance,
      hCursor: LoadCursorW(null_mut(), IDC_ARROW),
      lpszClassName: w!("TrayPulseProcesses"),
      ..zeroed()
    };
    RegisterClassW(&class);
    let mut work: RECT = zeroed();
    SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut work as *mut RECT).cast(), 0);
    let dpi = GetDpiForSystem() as i32;
    let width = scale(1190, dpi).min(work.right - work.left);
    let height = scale(770, dpi).min(work.bottom - work.top);
    let hwnd = CreateWindowExW(
      0,
      class.lpszClassName,
      w!("TrayPulse Toolkit — Processes"),
      WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
      (work.right + work.left - width) / 2,
      (work.bottom + work.top - height) / 2,
      width,
      height,
      null_mut(),
      null_mut(),
      instance,
      null(),
    );
    if !hwnd.is_null() {
      windows_sys::Win32::UI::Shell::DragAcceptFiles(hwnd, 1);
      ShowWindow(hwnd, SW_SHOW);
      let edit = GetDlgItem(hwnd, 1);
      let mut msg: MSG = zeroed();
      while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
        if msg.message == WM_KEYDOWN {
          match msg.wParam as u16 {
            VK_F if GetKeyState(VK_CONTROL as i32) < 0 => {
              SetFocus(edit);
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
                && GetKeyState(VK_CONTROL as i32) >= 0
                && GetKeyState(VK_MENU as i32) >= 0 =>
            {
              SetFocus(edit);
              msg.hwnd = edit;
            }
            VK_TAB => {
              SetFocus(if msg.hwnd == edit {
                GetDlgItem(hwnd, 2)
              } else {
                edit
              });
              continue;
            }
            _ => {}
          }
        }
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
      }
    }
    CloseHandle(mutex);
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
