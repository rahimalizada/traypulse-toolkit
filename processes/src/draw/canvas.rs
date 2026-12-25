//! One whole frame in memory, shown in a single copy. The pixels exist only while painting.
use super::*;

pub const BODY: usize = 0;
pub const SMALL: usize = 1;
pub const STRONG: usize = 2;
pub const NUMBER: usize = 3;
pub const VALUE: usize = 4;
pub const ICON: usize = 5;
pub const CODE: usize = 6;
pub const TITLE: usize = 7;
pub const TINY: usize = 8;
pub const BIG: usize = 9;
const FONTS: usize = 10;
/// Tallest text block, in logical pixels.
const INK: i32 = 72;

pub struct Painter {
  dc: HDC,
  /// Letters are drawn here, white on black, then blended into the frame. Windows'
  /// own blending makes small dark text look thin.
  ink: HDC,
  /// Coverage out of 256 for the sum of a letter pixel's three channels.
  weight: [u16; 766],
  blank: HGDIOBJ,
  dpi: i32,
  fonts: [HFONT; FONTS],
  heights: [i32; FONTS],
  pub(super) colors: Colors,
  pub detail_height: i32,
  frame: Cell<Frame>,
}

#[derive(Clone, Copy)]
struct Frame {
  bitmap: HBITMAP,
  bits: *mut u32,
  ink: HBITMAP,
  ink_bits: *mut u32,
  width: i32,
  height: i32,
  left: i32,
  origin: POINT,
  top: i32,
  clip: RECT,
}

/// How a curve is filled and drawn.
#[derive(Clone, Copy, Default)]
pub struct Stroke {
  /// Percent of the line color at the top of the area under the curve.
  pub fill: f32,
  pub dashed: bool,
}

impl Drop for Painter {
  fn drop(&mut self) {
    unsafe {
      DeleteDC(self.dc);
      DeleteDC(self.ink);
      for font in self.fonts {
        DeleteObject(font);
      }
    }
  }
}

fn mix(under: u32, color: u32, amount: f32) -> u32 {
  lay(under, color, (amount.clamp(0., 1.) * 256.) as u32)
}
/// `a` out of 256 of `color` over `under`.
fn lay(under: u32, color: u32, a: u32) -> u32 {
  let channel = |shift: u32| {
    let (u, c) = ((under >> shift) & 255, (color >> shift) & 255);
    ((u * (256 - a) + c * a) >> 8) << shift
  };
  channel(16) | channel(8) | channel(0)
}

/// Slopes that join the points smoothly without rising above a peak.
fn slopes(points: &[[f32; 2]]) -> Vec<f32> {
  let step = points
    .windows(2)
    .map(|w| (w[1][1] - w[0][1]) / (w[1][0] - w[0][0]).max(0.01))
    .collect::<Vec<_>>();
  (0..points.len())
    .map(|i| match (i.checked_sub(1).map(|j| step[j]), step.get(i)) {
      (Some(a), Some(&b)) if a * b > 0. => 2. * a * b / (a + b),
      _ => 0.,
    })
    .collect()
}

impl Painter {
  pub unsafe fn new(dpi: i32) -> Self {
    let dc = CreateCompatibleDC(null_mut());
    let ink = CreateCompatibleDC(null_mut());
    SetBkMode(ink, TRANSPARENT as i32);
    SetTextColor(ink, 0xffffff);
    let size = settings::pref(preferences::SIZE) as i32;
    let ui = settings::family(preferences::FONT);
    let light = if ui.starts_with("Segoe UI") {
      "Segoe UI Variable Display Light"
    } else {
      &ui
    };
    let mut heights = [0; FONTS];
    let mut index = 0;
    let fonts = [
      (13, ui.as_str(), "Segoe UI"),
      (12, &ui, "Segoe UI"),
      (14, &ui, "Segoe UI"),
      (35, light, "Segoe UI Light"),
      (20, &ui, "Segoe UI"),
      (16, "Segoe Fluent Icons", "Segoe MDL2 Assets"),
      (12, &settings::family(preferences::MONO), "Consolas"),
      (26, &ui, "Segoe UI"),
      (10, "Segoe Fluent Icons", "Segoe MDL2 Assets"),
      (28, "Segoe Fluent Icons", "Segoe MDL2 Assets"),
    ]
    .map(|(base, face, fallback)| {
      let icon = matches!(index, ICON | TINY | BIG);
      let height = if icon {
        base
      } else {
        (base * (11 + size) + 6) / 13
      };
      let create = |face: &str| {
        CreateFontW(
          -scale(height, dpi),
          0,
          0,
          0,
          400,
          0,
          0,
          0,
          DEFAULT_CHARSET as u32,
          0,
          0,
          CLEARTYPE_NATURAL_QUALITY,
          0,
          info::wide(face).as_ptr(),
        )
      };
      let mut font = create(face);
      let old = SelectObject(dc, font);
      let mut name = [0u16; 64];
      GetTextFaceW(dc, 64, name.as_mut_ptr());
      if !info::string(&name).eq_ignore_ascii_case(face) {
        let missing = font;
        font = create(fallback);
        SelectObject(dc, font);
        DeleteObject(missing);
      }
      let mut metrics: TEXTMETRICW = zeroed();
      GetTextMetricsW(dc, &mut metrics);
      heights[index] = metrics.tmHeight;
      SelectObject(dc, old);
      index += 1;
      font
    });
    Self {
      dc,
      ink,
      weight: std::array::from_fn(|v| ((v as f32 / 765.).powf(0.75) * 256.) as u16),
      blank: GetCurrentObject(dc, OBJ_BITMAP as u32),
      dpi,
      fonts,
      heights,
      colors: colors(),
      detail_height: 0,
      frame: Cell::new(zeroed()),
    }
  }
  pub fn font(&self) -> HFONT {
    self.fonts[BODY]
  }
  pub fn theme(&mut self) {
    self.colors = colors();
  }
  pub unsafe fn edit(&self, dc: HDC) -> LRESULT {
    SetTextColor(dc, rgb(self.colors.text));
    SetBkColor(dc, rgb(self.colors.field));
    SetDCBrushColor(dc, rgb(self.colors.field));
    GetStockObject(DC_BRUSH) as isize
  }
  pub fn px(&self, n: i32) -> i32 {
    scale(n, self.dpi)
  }
  pub unsafe fn measure(&self, s: &str) -> i32 {
    self.wide(s, BODY)
  }
  pub unsafe fn wide(&self, s: &str, font: usize) -> i32 {
    SelectObject(self.dc, self.fonts[font]);
    let text: Vec<_> = s.encode_utf16().take(256).collect();
    let mut size = zeroed();
    GetTextExtentPoint32W(self.dc, text.as_ptr(), text.len() as i32, &mut size);
    (size.cx * 96 + self.dpi - 1) / self.dpi
  }

  /// Start a frame of `width` × `height` device pixels. `left` is the page rail, in device pixels.
  pub unsafe fn begin(&self, width: i32, height: i32, left: i32) -> bool {
    let pixels = |height: i32| {
      let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
          biSize: size_of::<BITMAPINFOHEADER>() as u32,
          biWidth: width,
          biHeight: -height,
          biPlanes: 1,
          biBitCount: 32,
          ..zeroed()
        },
        ..zeroed()
      };
      let mut bits = null_mut();
      let bitmap = CreateDIBSection(self.dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
      (bitmap, bits.cast::<u32>())
    };
    if width < 1 || height < 1 {
      return false;
    }
    let (bitmap, bits) = pixels(height);
    let (ink, ink_bits) = pixels(self.px(INK));
    if bits.is_null() || ink_bits.is_null() {
      DeleteObject(bitmap);
      DeleteObject(ink);
      return false;
    }
    SelectObject(self.dc, bitmap);
    SelectObject(self.ink, ink);
    self.frame.set(Frame {
      bitmap,
      bits,
      ink,
      ink_bits,
      width,
      height,
      left,
      ..zeroed()
    });
    self.unclip();
    true
  }
  /// Show the finished frame in one copy and release its memory.
  pub unsafe fn end(&self, out: HDC) {
    let f = self.frame.replace(zeroed());
    SetViewportOrgEx(self.dc, 0, 0, null_mut());
    SelectClipRgn(self.dc, null_mut());
    BitBlt(out, 0, 0, f.width, f.height, self.dc, 0, 0, SRCCOPY);
    SelectObject(self.dc, self.blank);
    SelectObject(self.ink, self.blank);
    DeleteObject(f.bitmap);
    DeleteObject(f.ink);
  }
  /// Move the drawing origin. Everything after it uses `y` as the new zero.
  pub unsafe fn at(&self, y: i32) {
    let mut f = self.frame.get();
    f.origin = POINT {
      x: f.left,
      y: self.px(y),
    };
    f.top = y;
    self.frame.set(f);
    SetViewportOrgEx(self.dc, f.origin.x, f.origin.y, null_mut());
  }
  pub unsafe fn unclip(&self) {
    let mut f = self.frame.get();
    f.clip = RECT {
      left: 0,
      top: 0,
      right: f.width,
      bottom: f.height,
    };
    self.frame.set(f);
    SelectClipRgn(self.dc, null_mut());
    self.at(0);
  }
  /// Limit drawing to a part of the page, then draw from the page's top left corner.
  pub unsafe fn clip(&self, [x, y, w, h]: [i32; 4]) {
    self.unclip();
    let mut f = self.frame.get();
    let r = self.device([x, y, w, h]);
    f.clip = RECT {
      left: r.left.max(0),
      top: r.top.max(0),
      right: r.right.min(f.width),
      bottom: r.bottom.min(f.height),
    };
    self.frame.set(f);
    IntersectClipRect(
      self.dc,
      self.px(x),
      self.px(y),
      self.px(x + w),
      self.px(y + h),
    );
  }
  fn device(&self, [x, y, w, h]: [i32; 4]) -> RECT {
    let o = self.frame.get().origin;
    RECT {
      left: o.x + self.px(x),
      top: o.y + self.px(y),
      right: o.x + self.px(x + w),
      bottom: o.y + self.px(y + h),
    }
  }

  pub unsafe fn fill(&self, x: i32, y: i32, w: i32, h: i32, color: u32) {
    let rect = RECT {
      left: self.px(x),
      top: self.px(y),
      right: self.px(x + w),
      bottom: self.px(y + h),
    };
    SetDCBrushColor(self.dc, rgb(color));
    FillRect(self.dc, &rect, GetStockObject(DC_BRUSH));
  }
  pub unsafe fn icon(&self, icon: HICON, x: i32, y: i32, size: i32) {
    DrawIconEx(
      self.dc,
      self.px(x),
      self.px(y),
      icon,
      self.px(size),
      self.px(size),
      0,
      null_mut(),
      DI_NORMAL,
    );
  }
  pub unsafe fn glyph(&self, s: &str, area: [i32; 4], color: u32) {
    self.text(s, area, ICON, color, DT_CENTER);
  }

  /// Let `draw` put letters in a box, then blend them into the frame.
  unsafe fn letters(&self, rect: RECT, color: u32, draw: impl FnOnce(HDC, &mut RECT)) {
    let f = self.frame.get();
    let r = RECT {
      left: rect.left + f.origin.x,
      top: rect.top + f.origin.y,
      right: rect.right + f.origin.x,
      bottom: rect.bottom + f.origin.y,
    };
    let (left, right) = (r.left.max(f.clip.left), r.right.min(f.clip.right));
    let height = (r.bottom - r.top).min(self.px(INK));
    let (top, bottom) = (r.top.max(f.clip.top), (r.top + height).min(f.clip.bottom));
    if f.bits.is_null() || left >= right || top >= bottom {
      return;
    }
    let width = (right - left) as usize;
    GdiFlush();
    for y in 0..height {
      let start = f.ink_bits.add((y * f.width + left) as usize);
      std::slice::from_raw_parts_mut(start, width).fill(0);
    }
    let mut place = RECT {
      left: r.left,
      top: 0,
      right: r.right,
      bottom: height,
    };
    draw(self.ink, &mut place);
    GdiFlush();
    let bright = (color >> 8) & 255 > 140;
    for y in top..bottom {
      let start = f.ink_bits.add(((y - r.top) * f.width + left) as usize);
      let ink = std::slice::from_raw_parts(start, width);
      let start = f.bits.add((y * f.width + left) as usize);
      let row = std::slice::from_raw_parts_mut(start, width);
      for (under, &p) in row.iter_mut().zip(ink) {
        let p = p & 0xffffff;
        if p == 0 {
          continue;
        }
        let sum = (p >> 16) + ((p >> 8) & 255) + (p & 255);
        let a = if bright {
          sum * 256 / 765
        } else {
          self.weight[sum as usize] as u32
        };
        *under = lay(*under, color, a);
      }
    }
  }

  pub unsafe fn text(&self, s: &str, area: [i32; 4], font: usize, color: u32, align: u32) {
    let [x, y, w, h] = area;
    if w <= 0 || s.is_empty() {
      return;
    }
    let rect = RECT {
      left: self.px(x),
      top: self.px(y),
      right: self.px(x + w),
      bottom: self.px(y + h),
    };
    let mut buf = [0u16; 512];
    let mut len = 0;
    for (slot, ch) in buf.iter_mut().zip(s.encode_utf16()) {
      *slot = ch;
      len += 1;
    }
    self.letters(rect, color, |dc, rect| {
      SelectObject(dc, self.fonts[font]);
      // Numeric cells are single-line and right-aligned. Skip paragraph layout.
      if align == DT_RIGHT {
        SetTextAlign(dc, TA_RIGHT);
        ExtTextOutW(
          dc,
          rect.right,
          (rect.bottom - rect.top - self.heights[font]) / 2,
          ETO_CLIPPED,
          rect,
          buf.as_ptr(),
          len as u32,
          null(),
        );
        SetTextAlign(dc, TA_LEFT);
        return;
      }
      DrawTextW(
        dc,
        buf.as_ptr(),
        len,
        rect,
        align | DT_NOPREFIX | DT_END_ELLIPSIS | DT_VCENTER | DT_SINGLELINE,
      );
    });
  }
  /// Wrapped text. Returns the height it needs, up to `lines` lines, and draws it if asked.
  pub unsafe fn wrapped(
    &self,
    s: &str,
    [x, y, w]: [i32; 3],
    lines: i32,
    font: usize,
    color: u32,
    draw: bool,
  ) -> i32 {
    SelectObject(self.dc, self.fonts[font]);
    let text: Vec<_> = s.encode_utf16().take(600).collect();
    let mut r = RECT {
      left: self.px(x),
      top: self.px(y),
      right: self.px(x + w),
      bottom: self.px(y) + 1,
    };
    let flags = DT_NOPREFIX | DT_WORDBREAK | DT_EDITCONTROL;
    let len = text.len() as i32;
    let full = DrawTextW(self.dc, text.as_ptr(), len, &mut r, flags | DT_CALCRECT);
    let height = full.clamp(self.heights[font], self.heights[font] * lines);
    if draw {
      r.right = self.px(x + w);
      r.bottom = r.top + height;
      self.letters(r, color, |dc, r| {
        SelectObject(dc, self.fonts[font]);
        DrawTextW(dc, text.as_ptr(), len, r, flags | DT_END_ELLIPSIS);
      });
    }
    (height * 96 + self.dpi - 1) / self.dpi
  }

  /// `area` measured from the page's top left corner, for hit tests.
  pub fn absolute(&self, [x, y, w, h]: [i32; 4]) -> [i32; 4] {
    [x, y + self.frame.get().top, w, h]
  }
  /// Tint a box, strongest at `peak` and gone at its lower edge.
  pub unsafe fn shade(&self, area: [i32; 4], peak: i32, color: u32, strength: f32) {
    let r = self.device(area);
    let f = self.frame.get();
    if f.bits.is_null() {
      return;
    }
    GdiFlush();
    let height = (r.bottom - f.origin.y - self.px(peak)).max(1) as f32;
    for y in r.top.max(f.clip.top)..r.bottom.min(f.clip.bottom) {
      let amount = strength * (r.bottom - y) as f32 / height;
      for x in r.left.max(f.clip.left)..r.right.min(f.clip.right) {
        let p = &mut *f.bits.add((y * f.width + x) as usize);
        *p = mix(*p, color, amount);
      }
    }
  }

  /// A rounded box with smooth corners. `round` is the corner diameter.
  pub unsafe fn tile(&self, area: [i32; 4], round: i32, color: u32, border: u32) {
    let r = self.device(area);
    let f = self.frame.get();
    let (left, right) = (r.left.max(f.clip.left), r.right.min(f.clip.right));
    if left >= right || f.bits.is_null() {
      return;
    }
    GdiFlush();
    let radius = (self.px(round).min(r.right - r.left).min(r.bottom - r.top)) as f32 / 2.;
    let corner = (radius.ceil() as i32).max(1);
    for y in r.top.max(f.clip.top)..r.bottom.min(f.clip.bottom) {
      let row = std::slice::from_raw_parts_mut(
        f.bits.add((y * f.width + left) as usize),
        (right - left) as usize,
      );
      let dy = (y - r.top).min(r.bottom - 1 - y);
      let mut edge = |x: i32| {
        let dx = (x - r.left).min(r.right - 1 - x);
        let depth = if dx < corner && dy < corner {
          let a = (radius - dx as f32 - 0.5).max(0.);
          let b = (radius - dy as f32 - 0.5).max(0.);
          if a > 0. && b > 0. {
            radius - a.hypot(b)
          } else {
            dx.min(dy) as f32 + 0.5
          }
        } else {
          dx.min(dy) as f32 + 0.5
        };
        let p = &mut row[(x - left) as usize];
        *p = mix(*p, border, depth + 0.5);
        *p = mix(*p, color, depth - 0.5);
      };
      let start = (r.left + corner).clamp(left, right);
      let stop = (r.right - corner).clamp(start, right);
      for x in (left..start).chain(stop..right) {
        edge(x);
      }
      row[(start - left) as usize..(stop - left) as usize].fill(if dy == 0 {
        border
      } else {
        color
      });
    }
  }

  /// A rounded box with a thin border that lets a little of what is under it show.
  pub unsafe fn veil(&self, area: [i32; 4], round: i32, color: u32, border: u32) {
    let r = self.device(area);
    let f = self.frame.get();
    if f.bits.is_null() {
      return;
    }
    GdiFlush();
    let radius = self.px(round) as f32 / 2.;
    for y in r.top.max(f.clip.top)..r.bottom.min(f.clip.bottom) {
      let dy = (y - r.top).min(r.bottom - 1 - y) as f32 + 0.5;
      for x in r.left.max(f.clip.left)..r.right.min(f.clip.right) {
        let dx = (x - r.left).min(r.right - 1 - x) as f32 + 0.5;
        let depth = if dx < radius && dy < radius {
          radius - (radius - dx).hypot(radius - dy)
        } else {
          dx.min(dy)
        };
        let inside = (depth - 0.5).clamp(0., 1.);
        let p = &mut *f.bits.add((y * f.width + x) as usize);
        *p = mix(*p, border, (depth + 0.5).clamp(0., 1.) - inside);
        *p = mix(*p, color, inside * 0.78);
      }
    }
  }

  /// A smooth curve through `points`, in device pixels from the drawing origin.
  pub unsafe fn curve(&self, points: &[[f32; 2]], area: [i32; 4], color: u32, s: Stroke) {
    let f = self.frame.get();
    if points.len() < 2 || f.bits.is_null() {
      return;
    }
    GdiFlush();
    let r = self.device(area);
    let (ox, oy) = (f.origin.x as f32, f.origin.y as f32);
    let half = 0.9 * self.dpi as f32 / 96.;
    let slope = slopes(points);
    let mut i = 0;
    let mut at = |x: f32| {
      let x = x.clamp(points[0][0], points[points.len() - 1][0]);
      while i + 2 < points.len() && x > points[i + 1][0] {
        i += 1;
      }
      let ([x0, y0], [x1, y1]) = (points[i], points[i + 1]);
      let w = (x1 - x0).max(0.01);
      let t = ((x - x0) / w).clamp(0., 1.);
      let (t2, t3) = (t * t, t * t * t);
      y0 * (2. * t3 - 3. * t2 + 1.)
        + slope[i] * w * (t3 - 2. * t2 + t)
        + y1 * (3. * t2 - 2. * t3)
        + slope[i + 1] * w * (t3 - t2)
    };
    let (first, last) = (
      (ox + points[0][0]).floor() as i32,
      (ox + points[points.len() - 1][0]).ceil() as i32,
    );
    let top = r.top.max(f.clip.top);
    let floor = r.bottom.min(f.clip.bottom);
    let height = (r.bottom - r.top).max(1) as f32;
    let (dash, on) = (self.px(7), self.px(4));
    let mut before = at(first as f32 - ox);
    for x in first..last {
      let next = at((x + 1) as f32 - ox);
      let (mut lo, mut hi) = (before.min(next) + oy, before.max(next) + oy);
      before = next;
      if x < f.clip.left.max(r.left) || x >= f.clip.right.min(r.right) {
        continue;
      }
      let trim = ((hi - lo) / 2.).min(0.5);
      lo += trim;
      hi -= trim;
      let line = if s.dashed && (x - first) % dash >= on {
        0.
      } else {
        1.
      };
      let start = ((lo - half - 1.).floor() as i32).max(top);
      let end = if s.fill > 0. {
        floor
      } else {
        ((hi + half + 1.).ceil() as i32).min(floor)
      };
      for y in start..end {
        let center = y as f32 + 0.5;
        let p = &mut *f.bits.add((y * f.width + x) as usize);
        if s.fill > 0. && center > lo {
          let depth = (r.bottom as f32 - center) / height;
          *p = mix(*p, color, s.fill * depth);
        }
        let away = (lo - center).max(center - hi).max(0.);
        *p = mix(*p, color, (half + 0.5 - away).clamp(0., 1.) * line);
      }
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn smooth_curves_stay_between_their_points() {
    let points = [[0., 10.], [4., 10.], [8., 0.], [12., 10.]];
    assert_eq!(slopes(&points), [0., 0., 0., 0.]);
    let rising = slopes(&[[0., 0.], [1., 1.], [2., 2.]]);
    assert_eq!(rising, [0., 1., 0.]);
  }

  #[test]
  fn boxes_have_soft_corners_and_solid_centers() {
    unsafe {
      let p = Painter::new(96);
      assert!(p.begin(40, 20, 0));
      p.fill(0, 0, 40, 20, 0xffffff);
      p.tile([0, 0, 40, 20], 16, 0x000000, 0x000000);
      GdiFlush();
      let f = p.frame.get();
      let at = |x: i32, y: i32| *f.bits.add((y * f.width + x) as usize) & 0xffffff;
      assert_eq!(at(0, 0), 0xffffff);
      assert_eq!(at(20, 10), 0);
      assert!((0..8).any(|x| !matches!(at(x, 1), 0 | 0xffffff)));
      p.end(null_mut());
      assert!(p.frame.get().bits.is_null());
    }
  }
}
