#![windows_subsystem = "windows"]
mod sample;
use gpui_kit::{
  component::{
    input::{Input, InputEvent, InputState},
    scroll::Scrollbar,
    ActiveTheme, Icon, IconName,
  },
  prelude::*,
  *,
};
use sample::{Monitor, Process, Sample};
use std::{collections::VecDeque, time::Duration};
use windows_sys::{
  core::w,
  Win32::{Foundation::*, System::Threading::CreateMutexW},
};

const TITLE: &str = "TrayPulse Toolkit — Processes";
const METRICS: [(&str, u32); 5] = [
  ("CPU", 0x009de5),
  ("Memory", 0x8464ff),
  ("Disk", 0xe29616),
  ("Network", 0x18ae74),
  ("GPU", 0xf14f87),
];
const HEADERS: [&str; 7] = [
  "Name",
  "PID",
  "CPU",
  "Memory",
  "I/O read",
  "I/O write",
  "GPU",
];
const WIDTH: [f32; 7] = [0., 64., 66., 95., 90., 90., 62.];

fn main() {
  unsafe {
    let mutex = CreateMutexW(std::ptr::null(), 0, w!("Local\\TrayPulseProcesses"));
    if mutex.is_null() || GetLastError() == ERROR_ALREADY_EXISTS {
      return;
    }
    // Windows releases the instance guard when this process exits.
  }
  gpui_kit::application()
    .with_assets(gpui_kit::assets::Assets)
    .run(|cx| {
      gpui_kit::init(cx);
      cx.on_window_closed(|cx, _| cx.quit()).detach();
      let options = WindowOptions {
        titlebar: Some(TitlebarOptions {
          title: Some(TITLE.into()),
          ..Default::default()
        }),
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
          None,
          size(px(1190.), px(735.)),
          cx,
        ))),
        window_min_size: Some(size(px(850.), px(480.))),
        ..Default::default()
      };
      let task = gpui_kit::open_window(options, cx, |window, cx| {
        cx.new(|cx| Manager::new(window, cx))
      });
      cx.spawn(async move |cx| {
        if task.await.is_err() {
          cx.update(|cx| cx.quit());
        }
      })
      .detach();
    });
}

fn bytes(n: f64) -> String {
  if n >= 1073741824. {
    format!("{:.1} GB", n / 1073741824.)
  } else if n >= 1048576. {
    format!("{:.1} MB", n / 1048576.)
  } else if n >= 1024. {
    format!("{:.0} KB", n / 1024.)
  } else {
    format!("{n:.0} B")
  }
}

fn metric(i: usize, v: Option<f64>) -> String {
  match (i, v) {
    (_, None) => "—".into(),
    (0 | 4, Some(n)) => format!("{n:.0}%"),
    (1, Some(n)) => bytes(n),
    (_, Some(n)) => format!("{}/s", bytes(n)),
  }
}

fn chart(history: &VecDeque<[Option<f64>; 5]>, i: usize, scale: f64) -> impl IntoElement {
  let points: Vec<_> = history
    .iter()
    .map(|v| v[i].map(|v| (v / scale).clamp(0., 1.) as f32))
    .collect();
  canvas(
    |_, _, _| {},
    move |bounds, _, window, _| {
      let mut path = PathBuilder::stroke(px(1.6));
      let mut drawing = false;
      for (index, value) in points.iter().enumerate() {
        if let Some(y) = value {
          let x = (60 - points.len() + index) as f32 / 59.;
          let pos = point(
            bounds.left() + bounds.size.width * x,
            bounds.bottom() - px(1.) - (bounds.size.height - px(2.)) * *y,
          );
          if drawing {
            path.line_to(pos)
          } else {
            path.move_to(pos)
          }
          drawing = true;
        } else {
          drawing = false
        }
      }
      if let Ok(line) = path.build() {
        window.paint_path(line, rgb(METRICS[i].1));
      }
    },
  )
  .w_full()
  .h(px(37.))
}

#[derive(Clone, Copy)]
struct Colors {
  base: u32,
  panel: u32,
  line: u32,
  text: u32,
  muted: u32,
  selected: u32,
  hover: u32,
}

fn colors(cx: &App) -> Colors {
  if cx.theme().is_dark() {
    Colors {
      base: 0x171a20,
      panel: 0x21252c,
      line: 0x363c47,
      text: 0xf2f4f9,
      muted: 0xb1bace,
      selected: 0x264563,
      hover: 0x303946,
    }
  } else {
    Colors {
      base: 0xecf2f7,
      panel: 0xfafcfe,
      line: 0xdde4ec,
      text: 0x19212e,
      muted: 0x59667b,
      selected: 0xdcecff,
      hover: 0xedf3fa,
    }
  }
}
fn row() -> Div {
  div().flex().items_center()
}
fn column() -> Div {
  div().flex().flex_col()
}
fn cell(i: usize) -> Div {
  let d = row()
    .h_full()
    .px(px(7.))
    .overflow_hidden()
    .whitespace_nowrap();
  if i == 0 {
    d.flex_1().min_w_0()
  } else {
    d.w(px(WIDTH[i])).flex_none().justify_end()
  }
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

fn sorted(sample: &Sample, query: &str, sort: usize, desc: bool) -> [Vec<usize>; 2] {
  let mut groups = [vec![], vec![]];
  let query = query.trim().to_lowercase();
  for (index, p) in sample.rows.iter().enumerate() {
    if query.is_empty()
      || p.name.to_lowercase().contains(&query)
      || p.pid.to_string().contains(&query)
    {
      groups[usize::from(!p.app)].push(index);
    }
  }
  for group in &mut groups {
    group.sort_by(|a, b| {
      let (a, b) = (&sample.rows[*a], &sample.rows[*b]);
      let order = if sort == 0 {
        a.name
          .to_ascii_lowercase()
          .cmp(&b.name.to_ascii_lowercase())
      } else {
        values(a)[sort].total_cmp(&values(b)[sort])
      };
      (if desc { order.reverse() } else { order }).then(a.pid.cmp(&b.pid))
    });
  }
  groups
}

struct Manager {
  processor: String,
  input: Entity<InputState>,
  scroll: UniformListScrollHandle,
  sample: Sample,
  history: VecDeque<[Option<f64>; 5]>,
  sort: usize,
  desc: bool,
  collapsed: [bool; 2],
  details: bool,
  selected: Option<(u32, i64)>,
  path: Option<String>,
  failed: bool,
}

impl Manager {
  fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
    let input = cx.new(|cx| InputState::new(window, cx).placeholder("Search name or PID"));
    cx.subscribe(&input, |this, _, event: &InputEvent, cx| {
      if matches!(event, InputEvent::Change) {
        this.scroll.scroll_to_item(0, ScrollStrategy::Top);
        cx.notify();
      }
    })
    .detach();
    cx.spawn(async move |this, cx| {
      let mut monitor = cx.background_spawn(async { Monitor::new() }).await;
      loop {
        let (next, sample) = cx
          .background_spawn(async move {
            let sample = monitor.sample();
            (monitor, sample)
          })
          .await;
        monitor = next;
        if this
          .update(cx, |this, cx| {
            this.failed = sample.is_none();
            if let Some(sample) = sample {
              if this.history.len() == 60 {
                this.history.pop_front();
              }
              this.history.push_back(sample.values);
              this.sample = sample;
              if this.selection().is_none() {
                this.selected = None;
                this.path = None;
              }
            }
            cx.notify();
          })
          .is_err()
        {
          break;
        }
        cx.background_executor().timer(Duration::from_secs(1)).await;
      }
    })
    .detach();
    Self {
      processor: sample::processor_name(),
      input,
      scroll: UniformListScrollHandle::new(),
      sample: Sample::default(),
      history: VecDeque::new(),
      sort: 0,
      desc: false,
      collapsed: [false; 2],
      details: true,
      selected: None,
      path: None,
      failed: false,
    }
  }

  fn selection(&self) -> Option<&Process> {
    self
      .sample
      .rows
      .iter()
      .find(|p| Some((p.pid, p.started)) == self.selected)
  }

  fn card(&self, i: usize, c: Colors) -> Div {
    let (name, color) = METRICS[i];
    let scale = match i {
      1 => self.sample.total.max(1.),
      2 | 3 => self
        .history
        .iter()
        .filter_map(|v| v[i])
        .fold(1048576., f64::max),
      _ => 100.,
    };
    column()
      .flex_1()
      .min_w_0()
      .px(px(13.))
      .py(px(9.))
      .border_color(rgb(c.line))
      .when(i > 0, |el| el.border_l_1())
      .child(
        row()
          .gap_2()
          .text_color(rgb(c.muted))
          .child(div().size(px(6.)).rounded_full().bg(rgb(color)))
          .child(name)
          .child(div().flex_1())
          .child(div().text_size(px(11.)).child(metric(i, Some(scale)))),
      )
      .child(
        div()
          .text_size(px(25.))
          .line_height(px(34.))
          .child(metric(i, self.sample.values[i])),
      )
      .child(chart(&self.history, i, scale))
  }
  fn process_row(&self, p: &Process, c: Colors, cx: &Context<Self>) -> AnyElement {
    let key = (p.pid, p.started);
    let selected = self.selected == Some(key);
    let fields = [
      p.name.clone(),
      p.pid.to_string(),
      format!("{:.1}%", p.cpu),
      bytes(p.memory),
      metric(2, Some(p.read)),
      metric(2, Some(p.write)),
      metric(4, p.gpu),
    ];
    let heat = [
      0.,
      0.,
      p.cpu / 20.,
      p.memory / 2147483648.,
      p.read / 10485760.,
      p.write / 10485760.,
      p.gpu.unwrap_or(0.) / 30.,
    ];
    row()
      .id(("process", p.pid as usize))
      .h(px(30.))
      .w_full()
      .cursor_pointer()
      .when(selected, |d| d.bg(rgb(c.selected)))
      .hover(move |d| d.bg(rgb(c.hover)))
      .on_click(cx.listener(move |this, _, _, cx| {
        this.selected = (!selected).then_some(key);
        this.path = this.selected.and_then(|(pid, _)| sample::path(pid));
        this.details = true;
        cx.notify();
      }))
      .children(fields.into_iter().enumerate().map(|(i, text)| {
        let alpha = (heat[i].clamp(0., 1.) * 105.) as u32;
        cell(i)
          .when(i == 0, |d| {
            d.gap_2().pl(px(21.)).child(
              div()
                .size(px(8.))
                .flex_none()
                .rounded_sm()
                .bg(rgb(if p.app { 0x268ee0 } else { 0x98a6ba })),
            )
          })
          .when(i == 1, |d| d.text_color(rgb(c.muted)))
          .when(!selected && alpha > 0, |d| d.bg(rgba(0xeea13200 | alpha)))
          .child(div().truncate().child(text))
      }))
      .into_any_element()
  }

  fn sidebar(&self, c: Colors) -> impl IntoElement {
    let (title, items) = if let Some(p) = self.selection() {
      (
        p.name.clone(),
        vec![
          ("Process ID", p.pid.to_string()),
          (
            "Location",
            self.path.clone().unwrap_or_else(|| "Unavailable".into()),
          ),
          ("CPU", format!("{:.1}%", p.cpu)),
          ("Working set", bytes(p.memory)),
          ("Threads", p.threads.to_string()),
          ("Handles", p.handles.to_string()),
          ("I/O read", metric(2, Some(p.read))),
          ("I/O write", metric(2, Some(p.write))),
          ("GPU", metric(4, p.gpu)),
        ],
      )
    } else {
      (
        "This PC".into(),
        vec![
          ("Processor", self.processor.clone()),
          (
            "Logical processors",
            std::thread::available_parallelism().map_or_else(|_| "—".into(), |n| n.to_string()),
          ),
          ("Physical memory", bytes(self.sample.total)),
          ("Memory in use", metric(1, self.sample.values[1])),
          ("Disk activity", metric(2, self.sample.values[2])),
          ("Network traffic", metric(3, self.sample.values[3])),
        ],
      )
    };
    column()
      .id("details")
      .w(px(245.))
      .flex_none()
      .h_full()
      .overflow_y_scroll()
      .border_l_1()
      .border_color(rgb(c.line))
      .p_4()
      .gap_4()
      .child(
        div()
          .text_size(px(17.))
          .font_weight(FontWeight::SEMIBOLD)
          .child(title),
      )
      .when(self.selected.is_none(), |d| {
        d.child(
          column()
            .rounded_md()
            .border_1()
            .border_color(rgb(c.line))
            .p_3()
            .gap_2()
            .child(div().text_color(rgb(0x3194ed)).child("Tips"))
            .child(
              div()
                .text_color(rgb(c.muted))
                .child("Select a process to inspect it. Select it again to return to this PC."),
            ),
        )
      })
      .children(items.into_iter().map(|(label, value)| {
        let (symbol, color) = match label {
          "Processor" | "CPU" => ("\u{e950}", 0x149bdf),
          "Physical memory" | "Memory in use" | "Working set" => ("\u{e964}", 0x8971ef),
          "Network traffic" => ("\u{e701}", 0x19ad70),
          "Disk activity" | "I/O read" | "I/O write" => ("\u{eda2}", 0xd38c19),
          _ => ("\u{e946}", 0x7092bd),
        };
        row()
          .gap_2()
          .child(
            row()
              .flex_none()
              .size(px(30.))
              .justify_center()
              .rounded_md()
              .bg(rgba(color << 8 | 28))
              .text_color(rgb(color))
              .font_family("Segoe MDL2 Assets")
              .text_size(px(16.))
              .child(symbol),
          )
          .child(
            column()
              .min_w_0()
              .flex_1()
              .gap_1()
              .child(
                div()
                  .text_size(px(11.))
                  .text_color(rgb(c.muted))
                  .child(label),
              )
              .child(value),
          )
      }))
  }

  fn table(&self, c: Colors, cx: &Context<Self>) -> Div {
    let groups = sorted(
      &self.sample,
      &self.input.read(cx).value(),
      self.sort,
      self.desc,
    );
    let totals = groups.each_ref().map(|group| {
      let mut sum = [0.; 7];
      for &n in group {
        for (total, value) in sum.iter_mut().zip(values(&self.sample.rows[n])) {
          *total += value;
        }
      }
      sum
    });
    let count = groups.iter().map(Vec::len).sum::<usize>();
    let mut rows = Vec::new();
    for (i, g) in groups.iter().enumerate() {
      if g.is_empty() {
        continue;
      }
      rows.push((i, None));
      if !self.collapsed[i] {
        rows.extend(g.iter().map(|n| (i, Some(*n))));
      }
    }
    let head = row()
      .w_full()
      .flex_none()
      .h(px(43.))
      .border_b_1()
      .border_color(rgb(c.line))
      .children(HEADERS.into_iter().enumerate().map(|(i, label)| {
        let arrow = if self.sort != i {
          ""
        } else if self.desc {
          " ↓"
        } else {
          " ↑"
        };
        let total = match i {
          0 => format!("{count} processes"),
          2 => metric(0, self.sample.values[0]),
          3 => self.sample.values[1].map_or_else(
            || "—".into(),
            |v| format!("{:.0}%", 100. * v / self.sample.total),
          ),
          4 | 5 => metric(2, Some(totals[0][i] + totals[1][i])),
          6 => metric(4, self.sample.values[4]),
          _ => String::new(),
        };
        cell(i)
          .id(("sort", i))
          .cursor_pointer()
          .hover(move |d| d.bg(rgb(c.hover)))
          .on_click(cx.listener(move |this, _, _, cx| {
            this.desc = if this.sort == i { !this.desc } else { i >= 2 };
            this.sort = i;
            this.scroll.scroll_to_item(0, ScrollStrategy::Top);
            cx.notify();
          }))
          .child(
            column().when(i > 0, |d| d.items_end()).child(total).child(
              div()
                .text_size(px(11.))
                .text_color(rgb(c.muted))
                .child(format!("{label}{arrow}")),
            ),
          )
      }));
    let view = cx.entity();
    let empty = if self.failed {
      "Process list unavailable"
    } else if self.history.is_empty() {
      "Reading processes…"
    } else {
      "No matching processes"
    };
    column()
      .flex_1()
      .min_w_0()
      .h_full()
      .child(head)
      .when(count == 0, |d| d.child(div().p_4().child(empty)))
      .child(
        div()
          .relative()
          .flex()
          .flex_1()
          .min_h_0()
          .child(
            uniform_list("processes", rows.len(), move |range, _, cx| {
              view.update(cx, |this, cx| {
                range
                  .map(|n| {
                    let (i, index) = rows[n];
                    if let Some(index) = index {
                      return this.process_row(&this.sample.rows[index], c, cx);
                    }
                    let label = ["Apps", "Background processes"][i];
                    let arrow = if this.collapsed[i] { "›" } else { "⌄" };
                    row()
                      .id(("group", i))
                      .w_full()
                      .h(px(30.))
                      .cursor_pointer()
                      .bg(rgba([0x218fe31a, 0xcf498619][i]))
                      .child(
                        cell(0)
                          .gap_2()
                          .child(arrow)
                          .child(
                            div()
                              .size(px(7.))
                              .rounded_sm()
                              .bg(rgb([0x2084db, 0xcf4986][i])),
                          )
                          .child(div().font_weight(FontWeight::SEMIBOLD).child(label))
                          .child(
                            div()
                              .rounded_full()
                              .px_2()
                              .bg(rgb(c.panel))
                              .child(groups[i].len().to_string()),
                          ),
                      )
                      .child(cell(1))
                      .children(
                        [
                          format!("{:.1}%", totals[i][2]),
                          bytes(totals[i][3]),
                          metric(2, Some(totals[i][4])),
                          metric(2, Some(totals[i][5])),
                        ]
                        .into_iter()
                        .enumerate()
                        .map(|(col, text)| {
                          cell(col + 2)
                            .text_color(rgb(c.muted))
                            .text_size(px(12.))
                            .child(text)
                        }),
                      )
                      .child(cell(6))
                      .on_click(cx.listener(move |this, _, _, cx| {
                        this.collapsed[i] = !this.collapsed[i];
                        cx.notify();
                      }))
                      .into_any_element()
                  })
                  .collect()
              })
            })
            .track_scroll(&self.scroll)
            .flex_1()
            .w_full(),
          )
          .child(Scrollbar::vertical(&self.scroll)),
      )
  }
}

impl Render for Manager {
  fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
    let c = colors(cx);
    let threads: u32 = self.sample.rows.iter().map(|p| p.threads).sum();
    let handles: u32 = self.sample.rows.iter().map(|p| p.handles).sum();
    let up = self.sample.uptime;
    let show = self.details && window.viewport_size().width >= px(990.);
    column()
      .size_full()
      .p(px(10.))
      .pb(px(4.))
      .gap(px(9.))
      .bg(rgb(c.base))
      .text_color(rgb(c.text))
      .text_size(px(13.))
      .font_family("Segoe UI")
      .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
        if event.keystroke.modifiers.control && event.keystroke.key == "f" {
          this.input.update(cx, |input, cx| input.focus(window, cx));
          cx.stop_propagation();
        }
      }))
      .child(
        row()
          .justify_between()
          .flex_none()
          .h(px(36.))
          .child(
            column()
              .h_full()
              .justify_center()
              .px_2()
              .border_b_2()
              .border_color(rgb(0x1684ef))
              .font_weight(FontWeight::SEMIBOLD)
              .child("Processes"),
          )
          .child(
            div().w(px(365.)).child(
              Input::new(&self.input)
                .prefix(Icon::new(IconName::Search))
                .cleanable(true),
            ),
          )
          .child(
            row()
              .gap_2()
              .when(window.viewport_size().width >= px(990.), |d| {
                d.child(
                  div()
                    .id("toggle")
                    .cursor_pointer()
                    .bg(rgb(c.panel))
                    .border_1()
                    .border_color(rgb(c.line))
                    .rounded_md()
                    .px_3()
                    .py_1()
                    .hover(move |d| d.bg(rgb(c.hover)))
                    .child(if show { "Hide details" } else { "Show details" })
                    .on_click(cx.listener(|this, _, _, cx| {
                      this.details = !this.details;
                      cx.notify();
                    })),
                )
              }),
          ),
      )
      .child(
        row()
          .flex_none()
          .rounded_lg()
          .border_1()
          .border_color(rgb(c.line))
          .bg(rgb(c.panel))
          .children((0..5).map(|i| self.card(i, c))),
      )
      .child(
        row()
          .flex_1()
          .min_h_0()
          .overflow_hidden()
          .rounded_lg()
          .border_1()
          .border_color(rgb(c.line))
          .bg(rgb(c.panel))
          .child(self.table(c, cx))
          .when(show, |d| d.child(self.sidebar(c))),
      )
      .child(
        row()
          .flex_none()
          .text_color(rgb(c.muted))
          .text_size(px(12.))
          .px_2()
          .gap_5()
          .child(format!("Threads  {threads}"))
          .child(format!("Handles  {handles}"))
          .child(format!(
            "Up time  {}d {}h {}m",
            up / 1440,
            up / 60 % 24,
            up % 60
          ))
          .child(div().flex_1())
          .child(if self.failed {
            "Update failed"
          } else {
            "●  Updates every second"
          }),
      )
  }
}

#[cfg(test)]
mod tests {
  use super::{sorted, Process, Sample};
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
    assert_eq!(sorted(&sample, "", 0, false), [vec![1, 0], vec![2]]);
    assert_eq!(sorted(&sample, "2", 1, true), [vec![0, 1], vec![]]);
    assert_eq!(sorted(&sample, " BETA ", 0, false), [vec![0], vec![2]]);
  }
}
