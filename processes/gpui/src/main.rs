#![windows_subsystem = "windows"]
use gpui_kit::{
  component::{
    input::{Input, InputEvent, InputState},
    scroll::Scrollbar,
    ActiveTheme, Icon, IconName,
  },
  prelude::*,
  *,
};
use std::{
  collections::{HashMap, VecDeque},
  sync::{Arc, Mutex},
  time::{Duration, Instant},
};
use traypulse_processes::{launch, metric, tabs, Monitor, Row, View, LABELS, PACE};
const METRICS: [(&str, u32); 5] = [
  ("CPU", 0x009de5),
  ("Memory", 0x8464ff),
  ("Disk", 0xe29616),
  ("Network", 0x18ae74),
  ("GPU", 0xf14f87),
];
type Sampler = Arc<Mutex<Option<Monitor>>>;
fn main() {
  let Some(_instance) = launch::start(true) else {
    return;
  };
  let sampler: Sampler = Arc::default();
  let worker = sampler.clone();
  gpui_kit::application()
    .with_assets(gpui_kit::assets::Assets)
    .run(move |cx| {
      gpui_kit::init(cx);
      cx.on_window_closed(|cx, _| cx.quit()).detach();
      let options = WindowOptions {
        titlebar: Some(TitlebarOptions {
          appears_transparent: true,
          title: Some(launch::KIT_TITLE.into()),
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
      let task = gpui_kit::open_window(options, cx, move |window, cx| {
        cx.new(|cx| Manager::new(window, cx, worker))
      });
      cx.spawn(async move |cx| {
        if task.await.is_err() {
          cx.update(|cx| cx.quit());
        }
      })
      .detach();
    });
  // The framework can stop its event loop while the sampling future is asleep.
  // Explicitly release the trace and counters before returning from main.
  sampler.lock().unwrap().take();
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
  .h(px(30.))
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
fn cell(width: i32) -> Div {
  let d = row()
    .h_full()
    .px(px(6.))
    .overflow_hidden()
    .whitespace_nowrap();
  if width == 0 {
    d.flex_1().min_w_0()
  } else {
    d.w(px(width as f32)).flex_none().justify_end()
  }
}

struct Manager {
  icons: HashMap<usize, Arc<RenderImage>>,
  view: View,
  input: Entity<InputState>,
  scroll: UniformListScrollHandle,
  columns: Vec<(usize, i32)>,
  refresh: bool,
  pick: Option<Instant>,
}

impl Manager {
  fn new(window: &mut Window, cx: &mut Context<Self>, worker: Sampler) -> Self {
    let input =
      cx.new(|cx| InputState::new(window, cx).placeholder("Search name, PID, path or service"));
    cx.subscribe(&input, |this, _, event: &InputEvent, cx| {
      if matches!(event, InputEvent::Change) {
        let query = this.input.read(cx).value().to_string();
        if query != this.view.query {
          this.view.query = query;
          this.view.rebuild();
          this.scroll.scroll_to_item(0, ScrollStrategy::Top);
          cx.notify();
        }
      }
    })
    .detach();
    cx.spawn_in(window, async move |this, cx| {
      let mut next = Instant::now();
      let mut suspended = false;
      loop {
        let Ok((pause, refresh, interval, mask, key, picking)) =
          this.update_in(cx, |this, window, cx| {
            let picked = this.pick.is_some_and(|deadline| Instant::now() >= deadline);
            if picked {
              this.pick = None;
              this.view.pick_window();
            }
            if this.view.poll_owners() || picked {
              this.sync_input(window, cx);
              cx.notify();
            }
            let b = &this.view.browser;
            let refresh = std::mem::take(&mut this.refresh);
            let iconic = !window.is_visible();
            (
              iconic || (b.paused && !refresh),
              refresh,
              PACE[b.interval],
              this.view.mask(),
              this
                .view
                .selected
                .filter(|_| !this.view.hidden && b.marks.len() == 1),
              this.pick.is_some(),
            )
          })
        else {
          break;
        };
        if pause {
          if !suspended {
            if let Some(monitor) = worker.lock().unwrap().as_mut() {
              monitor.suspend();
            }
            suspended = true;
          }
        } else if suspended || refresh || Instant::now() >= next {
          suspended = false;
          next = Instant::now() + Duration::from_millis(interval.into());
          let sampler = worker.clone();
          let sample = cx
            .background_spawn(async move {
              let mut locked = sampler.lock().unwrap();
              let monitor = locked.get_or_insert_with(Monitor::new);
              monitor.details(key);
              monitor.sample(mask)
            })
            .await;
          if this
            .update_in(cx, |this, window, cx| {
              if this.view.restart_if_denied(&sample) {
                cx.quit();
                return;
              }
              this.view.refresh(sample);
              let mut current = HashMap::with_capacity(this.icons.len());
              for icon in this
                .view
                .sample
                .rows
                .iter()
                .filter_map(|p| p.icon.as_ref())
                .filter(|icon| icon.0 != 0)
              {
                if let std::collections::hash_map::Entry::Vacant(entry) = current.entry(icon.0) {
                  if let Some(image) = this.icons.remove(&icon.0).or_else(|| {
                    let pixels = image::RgbaImage::from_raw(16, 16, icon.bgra()?)?;
                    Some(Arc::new(RenderImage::new([image::Frame::new(pixels)])))
                  }) {
                    entry.insert(image);
                  }
                }
              }
              for (_, icon) in std::mem::replace(&mut this.icons, current) {
                let _ = window.drop_image(icon);
              }
              cx.notify();
            })
            .is_err()
          {
            break;
          }
        }
        cx.background_executor()
          .timer(Duration::from_millis(if picking { 100 } else { 500 }))
          .await;
      }
    })
    .detach();
    Self {
      icons: HashMap::new(),
      view: View::load(),
      input,
      scroll: UniformListScrollHandle::new(),
      columns: Vec::new(),
      refresh: true,
      pick: None,
    }
  }

  fn sync_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    if self.view.query != self.input.read(cx).value().as_ref() {
      self.input.update(cx, |input, cx| {
        input.set_value(self.view.query.clone(), window, cx)
      });
    }
    self
      .scroll
      .scroll_to_item(self.view.first.max(0) as usize, ScrollStrategy::Top);
  }
  fn menu(&mut self, kind: usize, window: &mut Window, cx: &mut Context<Self>) {
    let id = self.view.popup(kind, self.columns.len());
    match id {
      18 | 70..=73 | 100..=279 => self.refresh = true,
      23 => self.pick = Some(Instant::now() + Duration::from_secs(3)),
      35 => self.input.update(cx, |input, cx| input.focus(window, cx)),
      _ => {}
    }
    if matches!(id, 1..=4 | 25 | 27 | 35) {
      self.sync_input(window, cx);
    }
    cx.notify();
  }
  fn title_bar(&self, c: Colors, window: &Window, cx: &Context<Self>) -> Div {
    let drag = || {
      row()
        .flex_1()
        .h_full()
        .window_control_area(WindowControlArea::Drag)
    };
    row()
      .h(px(36.))
      .flex_none()
      .child(
        drag()
          .gap_2()
          .child(
            row()
              .size(px(18.))
              .rounded_sm()
              .justify_center()
              .bg(rgb(0x182736))
              .text_color(rgb(0xd9e6ff))
              .font_family("Segoe MDL2 Assets")
              .child("\u{eca5}"),
          )
          .child("TrayPulse"),
      )
      .child(
        div().w(px(310.)).child(
          Input::new(&self.input)
            .prefix(Icon::new(IconName::Search))
            .cleanable(true)
            .when(self.view.query.is_empty(), |input| {
              input.suffix(
                div()
                  .text_size(px(10.))
                  .text_color(rgb(c.muted))
                  .child("Ctrl+F"),
              )
            }),
        ),
      )
      .child(
        row()
          .flex_1()
          .h_full()
          .child(drag())
          .child(
            row()
              .id("pin")
              .h_full()
              .w(px(38.))
              .justify_center()
              .cursor_pointer()
              .font_family("Segoe MDL2 Assets")
              .child("\u{e718}")
              .when(self.view.pinned, |d| d.text_color(rgb(0x1684ef)))
              .hover(move |d| d.bg(rgb(c.hover)))
              .on_click(cx.listener(|this, _, _, cx| {
                this.view.toggle_pin();
                cx.notify();
              })),
          )
          .children(
            [
              ("\u{e921}", WindowControlArea::Min),
              (
                if window.is_maximized() {
                  "\u{e923}"
                } else {
                  "\u{e922}"
                },
                WindowControlArea::Max,
              ),
              ("\u{e8bb}", WindowControlArea::Close),
            ]
            .into_iter()
            .enumerate()
            .map(|(i, (icon, area))| {
              row()
                .id(("caption", i))
                .h_full()
                .w(px(38.))
                .justify_center()
                .font_family("Segoe MDL2 Assets")
                .child(icon)
                .window_control_area(area)
                .hover(move |d| {
                  if i == 2 {
                    d.bg(rgb(0xc42b1c)).text_color(rgb(0xffffff))
                  } else {
                    d.bg(rgb(c.hover))
                  }
                })
                .on_click(move |_, window, _| match i {
                  0 => window.minimize_window(),
                  1 => window.zoom_window(),
                  _ => window.remove_window(),
                })
            }),
          ),
      )
  }

  fn navigation(&self, width: i32, c: Colors, cx: &Context<Self>) -> Div {
    let b = &self.view.browser;
    row()
      .h(px(32.))
      .flex_none()
      .children(tabs(width).map(|(name, w)| {
        let tab = column()
          .w(px(w as f32))
          .h_full()
          .flex_none()
          .justify_center()
          .items_center()
          .child(name);
        if name == "Processes" {
          tab
            .id("processes-tab")
            .relative()
            .cursor_pointer()
            .font_weight(FontWeight::SEMIBOLD)
            .child(
              div()
                .absolute()
                .bottom(px(3.))
                .w(px(14.))
                .h(px(3.))
                .rounded_full()
                .bg(rgb(0x1684ef)),
            )
            .on_click(cx.listener(|this, _, window, cx| this.menu(0, window, cx)))
            .into_any_element()
        } else {
          tab
            .id(name)
            .tooltip(|window, cx| {
              gpui_kit::component::tooltip::Tooltip::new("Not available yet").build(window, cx)
            })
            .text_color(rgb(c.muted))
            .cursor_not_allowed()
            .into_any_element()
        }
      }))
      .child(div().flex_1())
      .children(
        [
          (1, "\u{eca5}"),
          (2, "\u{e8d4}"),
          (3, "\u{e8fd}"),
          (0, "\u{e8a9}"),
          (11, "\u{e734}"),
          (10, "\u{ed1a}"),
          (38, "\u{e8a0}"),
          (23, "\u{e81d}"),
          (99, "\u{e712}"),
        ]
        .into_iter()
        .filter(move |(id, _)| *id != 38 || width >= 950)
        .map(|(id, icon)| {
          let active = match id {
            1..=3 => b.mode + 1 == id,
            11 => b.only_focus,
            10 => b.hide_system,
            38 => !self.view.hidden,
            _ => false,
          };
          row()
            .id(("toolbar", id))
            .tooltip(move |window, cx| {
              gpui_kit::component::tooltip::Tooltip::new(match id {
                1 => "Apps",
                2 => "Tree",
                3 => "List",
                0 => "Columns",
                11 => "Focus list",
                10 => "Hide system session",
                38 => "Toggle details",
                23 => "Pick a window in three seconds",
                _ => "Tools",
              })
              .build(window, cx)
            })
            .ml(px(if id == 1 {
              0.
            } else if id == 23 {
              11.
            } else {
              5.
            }))
            .flex_none()
            .w(px(28.))
            .h(px(25.))
            .justify_center()
            .rounded_sm()
            .bg(rgb(if active { c.selected } else { c.panel }))
            .border_1()
            .border_color(rgb(c.line))
            .when(active, |d| d.text_color(rgb(0x1684ef)))
            .font_family("Segoe MDL2 Assets")
            .text_size(px(14.))
            .child(icon)
            .cursor_pointer()
            .hover(move |d| d.bg(rgb(c.hover)))
            .on_click(cx.listener(move |this, _, window, cx| {
              match id {
                0 => this.menu(2, window, cx),
                99 => this.menu(1, window, cx),
                23 => this.pick = Some(Instant::now() + Duration::from_secs(3)),
                _ => {
                  this.view.toolbar(id, this.columns.len());
                  this.scroll.scroll_to_item(0, ScrollStrategy::Top);
                }
              }
              cx.notify();
            }))
        }),
      )
  }

  fn card(&self, i: usize, c: Colors) -> Div {
    let (name, color) = METRICS[i];
    let scale = match i {
      1 => self.view.sample.total.max(1.),
      2 | 3 => self
        .view
        .history
        .iter()
        .filter_map(|v| v[i])
        .fold(1048576., f64::max),
      _ => 100.,
    };
    column()
      .when(i == 0, |d| d.w(relative(0.245)).flex_none())
      .when(i != 0, |d| d.flex_1())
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
          .flex()
          .items_baseline()
          .gap_1()
          .text_size(px(27.))
          .font_weight(FontWeight::LIGHT)
          .line_height(px(34.))
          .child(self.view.sample.values[i].map_or("—".into(), |n| match i {
            1 => format!("{:.1}", n / 1073741824.),
            2 | 3 => format!("{:.1}", n / 1048576.),
            _ => format!("{n:.0}"),
          }))
          .when(self.view.sample.values[i].is_some(), |d| {
            d.child(
              div()
                .text_size(px(12.))
                .text_color(rgb(c.muted))
                .child(match i {
                  1 => format!("/ {}", metric(1, Some(scale))),
                  2 | 3 => "MB/s".into(),
                  _ => "%".into(),
                }),
            )
          }),
      )
      .child(
        div()
          .relative()
          .child(chart(&self.view.history, i, scale))
          .child(
            div()
              .absolute()
              .left_0()
              .top_0()
              .text_color(rgb(c.muted))
              .text_size(px(11.))
              .child(self.view.card_note(i)),
          ),
      )
  }
  fn sidebar(&self, c: Colors, cx: &Context<Self>) -> impl IntoElement {
    let (title, items) = self.view.details();
    column()
      .id("details")
      .w(px(276.))
      .flex_none()
      .h_full()
      .overflow_y_scroll()
      .border_l_1()
      .border_color(rgb(c.line))
      .p_4()
      .gap_4()
      .child(
        row().gap_2().child(div().font_family("Segoe MDL2 Assets").text_size(px(20.)).child("\u{e7f4}"))
          .child(div().flex_1().truncate().text_size(px(17.)).font_weight(FontWeight::SEMIBOLD).child(title))
          .children([(39,"\u{e8c8}"),(38,"\u{e890}")].into_iter().map(|(id,glyph)|div().id(("details",id)).cursor_pointer().font_family("Segoe MDL2 Assets").child(glyph)
          .on_click(cx.listener(move |this,_,_,cx|{this.view.toolbar(id,this.columns.len());cx.notify();})))),
      )
      .when(self.view.selected.is_none(), |d| {
        d.child(
          column()
            .rounded_md()
            .border_1()
            .border_color(rgb(c.line))
            .p_3()
            .gap_2()
            .child(row().id("tips").cursor_pointer().text_color(rgb(0x3194ed)).child("Tips").child(div().flex_1()).child(if self.view.tips_hidden {"⌄"} else {"⌃"})
              .on_click(cx.listener(|this,_,_,cx|{this.view.tips_hidden = !this.view.tips_hidden;cx.notify();})))
            .when(!self.view.tips_hidden,|d|d
            .child(
              div()
                .text_color(rgb(c.muted))
                .child("Select a process to inspect it. Select it again to return to this PC. Use the pane button to collapse details."),
            )),
        )
      })
      .children(items.into_iter().map(|(label, value)| {
        let (symbol, color) = match label {
          "Processor" | "CPU" => ("\u{e950}", 0x149bdf),
          "Memory" | "Physical memory" | "Memory in use" | "Working set" => ("\u{e964}", 0x8971ef),
          "Network" | "Network traffic" => ("\u{e701}", 0x19ad70),
          "Graphics" => ("\u{e7f4}", 0x19ad70),
          "Storage" | "Disk activity" | "I/O read" | "I/O write" => ("\u{eda2}", 0xd38c19),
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

  fn process_row(&self, n: usize, c: Colors, cx: &Context<Self>) -> AnyElement {
    let v = &self.view;
    let Some(&item) = v.rows.get(n) else {
      return div().into_any_element();
    };
    let mut badge = None;
    let mut exe = None;
    let mut icon = None;
    let (name, arrow, indent, selected, background) = match item {
      Row::Group(i) | Row::App(i) => {
        let g = &v.browser.groups[i];
        let app = matches!(item, Row::App(_));
        let expanded = if app {
          v.browser.expanded.contains(&g.id)
        } else {
          !v.browser.folded.contains(&g.id)
        };
        let count = if g.apps > 0 { g.apps } else { g.members.len() };
        let group_color = match g.label.as_str() {
          "Background" => 0xcf498619,
          "System" => 0x8865cd19,
          _ => 0x218fe31a,
        };
        badge = Some(count.to_string());
        let label = if app {
          let p = g
            .members
            .iter()
            .map(|&i| &v.sample.rows[i])
            .find(|p| p.app)
            .unwrap_or(&v.sample.rows[g.members[0]]);
          icon = p.icon.as_ref().and_then(|icon| self.icons.get(&icon.0));
          exe = Some(p.name.clone());
          p.friendly()
        } else if g.label == "Background" {
          "Background processes"
        } else {
          &g.label
        };
        (
          label.to_owned(),
          if expanded { "⌄" } else { "›" },
          0,
          app
            && g
              .members
              .iter()
              .all(|&i| v.browser.marks.contains(&v.sample.rows[i].key())),
          if app { 0 } else { group_color },
        )
      }
      Row::Item(i, depth, children) => {
        let p = &v.sample.rows[i];
        let expanded = if children {
          !v.browser.closed.contains(&p.key())
        } else {
          v.browser.windows.contains(&p.key())
        };
        let arrow = if expanded {
          "⌄"
        } else if children || !p.windows.is_empty() || !p.services.is_empty() {
          "›"
        } else {
          "·"
        };
        icon = p.icon.as_ref().and_then(|icon| self.icons.get(&icon.0));
        if !p.extra.role.is_empty() {
          exe = Some(p.extra.role.to_owned());
        } else if p.friendly() != p.name {
          exe = Some(p.name.clone());
        }
        if p.suspended {
          badge = Some("Suspended".into());
        }
        (
          p.friendly().to_owned(),
          arrow,
          depth.min(6),
          v.browser.marks.contains(&p.key()),
          0,
        )
      }
      Row::Window(i, j) => (v.sample.rows[i].windows[j].1.clone(), "↳", 1, false, 0),
      Row::Service(i, j) => (
        v.sample.rows[i]
          .services
          .lines()
          .nth(j)
          .unwrap_or_default()
          .to_string(),
        "↳",
        1,
        false,
        0,
      ),
    };
    let line = row()
      .id(("row", n))
      .w_full()
      .h(px(24.))
      .cursor_pointer()
      .when(background != 0, |d| d.bg(rgba(background)))
      .when(selected, |d| d.bg(rgb(c.selected)))
      .hover(move |d| d.bg(rgb(c.hover)))
      .on_click(cx.listener(move |this, _, window, cx| {
        let m = window.modifiers();
        this.view.activate(n, false, m.control, m.shift);
        cx.notify();
      }))
      .on_mouse_down(
        MouseButton::Right,
        cx.listener(move |this, _, window, cx| {
          if let Some(r) = this.view.rows.get(n).copied() {
            match r {
              Row::Group(i) | Row::App(i) => {
                let b = &mut this.view.browser;
                b.marks = b.groups[i]
                  .members
                  .iter()
                  .map(|&i| this.view.sample.rows[i].key())
                  .collect();
                this.view.selected = b.marks.iter().next().copied();
              }
              _ if !selected => this.view.select(n, false, false),
              _ => {}
            }
            this.menu(1, window, cx);
          }
        }),
      )
      .child(
        cell(0)
          .pl(px(6. + indent as f32 * 14.))
          .child(
            div()
              .id(("expand", n))
              .w(px(19.))
              .flex_none()
              .text_color(rgb(c.muted))
              .child(arrow)
              .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.view.activate(n, true, false, false);
                cx.notify();
              })),
          )
          .gap(px(5.))
          .when(background != 0, |d| {
            d.child(
              div()
                .size(px(7.))
                .flex_none()
                .rounded_sm()
                .bg(rgb(background >> 8)),
            )
          })
          .when_some(icon, |d, icon| {
            d.child(img(icon.clone()).size(px(16.)).flex_none())
          })
          .when(
            icon.is_none() && matches!(item, Row::App(_) | Row::Item(..)),
            |d| {
              d.child(
                div()
                  .font_family("Segoe MDL2 Assets")
                  .text_color(rgb(c.muted))
                  .child("\u{e737}"),
              )
            },
          )
          .child(
            div()
              .truncate()
              .when(background != 0, |d| d.font_weight(FontWeight::SEMIBOLD))
              .child(name),
          )
          .when_some(badge, |d, b| {
            d.child(
              div()
                .flex_none()
                .rounded_full()
                .px(px(6.))
                .text_size(px(10.))
                .bg(if background == 0 {
                  rgba(0x8090a020)
                } else {
                  rgba(background | 0x22)
                })
                .child(b),
            )
          })
          .when_some(exe, |d, e| {
            d.child(div().truncate().text_color(rgb(c.muted)).child(e))
          }),
      );
    if matches!(item, Row::Window(..) | Row::Service(..)) {
      return line.into_any_element();
    }
    line
      .children(self.columns.iter().map(|&(field, width)| {
        let (text, heat) = match item {
          Row::Item(i, ..) => {
            let p = &v.sample.rows[i];
            let heat = match field {
              2 => p.cpu / 20.,
              3 => p.memory / 2147483648.,
              4 | 5 | 66 | 67 | 74 => p.number(field) / 10485760.,
              6 => p.gpu.unwrap_or_default() / 30.,
              _ => 0.,
            };
            (p.field(field), heat)
          }
          Row::Group(i) => (v.group_cell(i, field, false), 0.),
          Row::App(i) => (v.group_cell(i, field, true), v.app_heat(i, field)),
          _ => unreachable!(),
        };
        let alpha = (heat.clamp(0., 1.) * 105.) as u32;
        cell(width)
          .when(field == 1 || text == "—", |d| d.text_color(rgb(c.muted)))
          .when(!selected && alpha > 0, |d| d.bg(rgba(0xeea13200 | alpha)))
          .child(div().truncate().child(text))
      }))
      .into_any_element()
  }
  fn table(&self, c: Colors, cx: &Context<Self>) -> Div {
    let v = &self.view;
    let count = v.browser.filtered.len();
    let head = row()
      .w_full()
      .flex_none()
      .h(px(43.))
      .border_b_1()
      .border_color(rgb(c.line))
      .children(
        std::iter::once((0, 0))
          .chain(self.columns.iter().copied())
          .map(|(i, width)| {
            let arrow = if v.sort != i {
              ""
            } else if v.desc {
              " ↓"
            } else {
              " ↑"
            };
            let total = match i {
              0 => format!("{count} processes"),
              2 => metric(0, v.sample.values[0]),
              3 => v.sample.values[1].map_or_else(
                || "—".into(),
                |x| format!("{:.0}%", x * 100. / v.sample.total),
              ),
              4 | 5 => metric(
                2,
                Some(
                  v.browser
                    .filtered
                    .iter()
                    .map(|&n| v.sample.rows[n].number(i))
                    .sum(),
                ),
              ),
              6 => metric(4, v.sample.values[4]),
              66 | 67 | 74 => metric(
                2,
                v.browser
                  .filtered
                  .iter()
                  .map(|&n| v.sample.rows[n].activity[i - 66])
                  .sum(),
              ),
              _ => String::new(),
            };
            cell(width)
              .id(("sort", i))
              .cursor_pointer()
              .hover(move |d| d.bg(rgb(c.hover)))
              .on_click(cx.listener(move |this, _, _, cx| {
                this.view.sort_by(i);
                this.scroll.scroll_to_item(0, ScrollStrategy::Top);
                cx.notify();
              }))
              .child(
                column().when(i > 0, |d| d.items_end()).child(total).child(
                  div()
                    .text_size(px(11.))
                    .text_color(rgb(c.muted))
                    .child(format!("{}{arrow}", LABELS[i])),
                ),
              )
          }),
      );
    let view = cx.entity();
    let empty = if v.failed {
      "Process list unavailable"
    } else if v.history.is_empty() {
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
            uniform_list("processes", v.rows.len(), move |range, _, cx| {
              view.update(cx, |this, cx| {
                range.map(|n| this.process_row(n, c, cx)).collect()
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
    let width = f32::from(window.viewport_size().width) as i32;
    let show = !self.view.hidden && window.viewport_size().width >= px(950.);
    self.columns = self
      .view
      .columns(f32::from(window.viewport_size().width) as i32);
    column()
      .size_full()
      .px(px(10.))
      .bg(rgb(c.base))
      .text_color(rgb(c.text))
      .text_size(px(12.))
      .font_family("Segoe UI")
      .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
        match event.keystroke.key.as_str() {
          "f" if event.keystroke.modifiers.control => {
            this.input.update(cx, |input, cx| input.focus(window, cx))
          }
          "escape" => this
            .input
            .update(cx, |input, cx| input.set_value("", window, cx)),
          "f5" => this.refresh = true,
          "space" if !this.input.focus_handle(cx).is_focused(window) => {
            this.view.browser.paused = !this.view.browser.paused
          }
          _ => return,
        }
        cx.stop_propagation();
        cx.notify();
      }))
      .child(self.title_bar(c, window, cx))
      .child(self.navigation(width, c, cx))
      .child(
        row()
          .flex_none()
          .h(px(101.))
          .mb(px(8.))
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
          .when(show, |d| d.child(self.sidebar(c, cx))),
      )
      .child(
        row()
          .flex_none()
          .text_color(rgb(c.muted))
          .h(px(24.))
          .text_size(px(11.))
          .gap_3()
          .child(
            div()
              .rounded_full()
              .border_1()
              .border_color(rgb(c.line))
              .px_2()
              .child(concat!("v", env!("CARGO_PKG_VERSION"))),
          )
          .child(div().truncate().child(self.view.status()))
          .child(div().flex_1())
          .when(self.view.sample.activity_error.is_some(), |d| {
            d.child("Limited counters")
          })
          .child(
            row()
              .id("updates")
              .gap_1()
              .rounded_full()
              .border_1()
              .border_color(rgb(c.line))
              .px_2()
              .cursor_pointer()
              .child(div().size(px(5.)).bg(rgb(0x1684ef)).rounded_full())
              .child(self.view.cadence())
              .on_click(cx.listener(|this, _, window, cx| this.menu(1, window, cx))),
          )
          .child(
            div()
              .rounded_full()
              .border_1()
              .border_color(rgb(c.line))
              .px_2()
              .child(self.view.access()),
          ),
      )
  }
}
