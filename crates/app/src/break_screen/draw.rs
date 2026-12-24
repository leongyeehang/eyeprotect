//! Paints the break screen into a plain pixel buffer.
use super::{
    blur::{Image, BACKGROUND},
    text::{Fitted, Fonts, Weight, LINE_HEIGHT},
};
use eyeprotect_core::engine::Nudge;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ButtonId {
    Snooze,
    Skip,
    Hold,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
}

#[derive(Clone, Copy)]
pub struct View<'a> {
    pub background: Option<&'a Image>,
    pub fonts: &'a Fonts,
    pub title: &'a str,
    pub text: &'a str,
    pub popup: bool,
    pub strict: bool,
    pub snooze: bool,
    /// Only the title and a picture, in a window the size of `NOTE`.
    pub note: Option<Nudge>,
    pub seconds_left: u64,
    pub hold_progress: f32,
    /// From nearly 0.0 to 1.0.
    pub eye_open: f32,
    /// Where the eye looks, from its middle, on a 200 by 100 grid.
    pub gaze: (f32, f32),
}

/// What to repaint. The smaller parts are the ones that change during a break.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    All,
    Eye,
    /// Only where the iris is now and where it was, when the lids stay still.
    Iris {
        from: (f32, f32),
    },
    Countdown,
    Hold,
}

/// Size of the popup before display scaling.
pub const POPUP: (f32, f32) = (380.0, 180.0);
/// Size of a small reminder before display scaling.
pub const NOTE: (f32, f32) = (330.0, 84.0);
/// The fullscreen design is drawn for this size and scaled to the monitor.
const FULL: (f32, f32) = (1600.0, 900.0);

const TEXT: u32 = 0xDBE4E9;
const WHITE: u32 = 0xFFFFFF;
const EYE_WHITE: u32 = 0xDBE4E9;
const IRIS: u32 = 0x5F7F99;
const PUPIL: u32 = 0x172B3D;
const GLINT: u32 = 0xF4CF8A;
const LOWER_LID: u32 = 0x9DB4C5;
/// How strongly buttons lighten what is behind them, out of 1.0.
const BUTTON: f32 = 0.14;
const BUTTON_FILL: f32 = 0.24;

/// Thick lines through these points, painted in order: colour, half the thickness, points.
/// A single place is written twice, which makes a dot.
type Stroke = (u32, f32, &'static [(f32, f32)]);
const PERSON: &[Stroke] = &[
    // Chair: back and seat, then its foot.
    (IRIS, 3.0, &[(76.0, 32.0), (76.0, 73.0), (40.0, 73.0)]),
    (IRIS, 3.0, &[(58.0, 73.0), (58.0, 95.0)]),
    (IRIS, 3.0, &[(44.0, 95.0), (72.0, 95.0)]),
    // Legs, back, head and arm.
    (EYE_WHITE, 6.0, &[(60.0, 62.0), (28.0, 62.0), (28.0, 92.0), (20.0, 92.0)]),
    (EYE_WHITE, 8.0, &[(60.0, 37.0), (60.0, 60.0)]),
    (EYE_WHITE, 10.0, &[(58.0, 13.0), (58.0, 13.0)]),
    (LOWER_LID, 3.5, &[(59.0, 38.0), (52.0, 52.0), (34.0, 50.0)]),
];

struct Layout {
    /// The eye, or the picture that takes its place.
    eye: Rect,
    title: Fitted,
    text: Fitted,
    /// Left edge or centre of the words, depending on `centered`.
    words_x: f32,
    title_top: f32,
    text_top: f32,
    centered: bool,
    countdown: Rect,
    countdown_size: f32,
    buttons: Vec<(ButtonId, Rect)>,
    label: f32,
}

impl Layout {
    fn new(width: u32, height: u32, v: &View) -> Layout {
        let (w, h) = (width as f32, height as f32);
        let full = match (v.note.is_some(), v.popup) {
            (true, _) => NOTE,
            (false, true) => POPUP,
            (false, false) => FULL,
        };
        let s = (w / full.0).min(h / full.1);
        let fit = |text, weight, size: f32, fw: f32, fh: f32| {
            v.fonts.fit(text, weight, size * s, fw * s, fh * s)
        };
        let ids: &[ButtonId] = match (v.strict, v.snooze) {
            (true, _) => &[ButtonId::Hold],
            (false, true) => &[ButtonId::Snooze, ButtonId::Skip],
            (false, false) => &[ButtonId::Skip],
        };
        // Buttons are as wide as their words, plus room on both sides.
        let row = |left: f32, top: f32, size: f32, pad: f32, bh: f32, gap: f32| {
            let mut x = left;
            let mut place = |id: &ButtonId| {
                let words = v.fonts.width(label(*id, v.popup), Weight::Regular, size * s);
                let rect = Rect { x, y: top, w: words + 2.0 * pad * s, h: bh * s };
                x += rect.w + gap * s;
                (*id, rect)
            };
            ids.iter().map(&mut place).collect::<Vec<_>>()
        };

        if v.note.is_some() {
            let title = fit(v.title, Weight::SemiBold, 18.0, 206.0, 64.0);
            let (pw, ph) = if v.note == Some(Nudge::Posture) { (64.0, 64.0) } else { (68.0, 34.0) };
            let nowhere = Rect { x: 0.0, y: 0.0, w: 0.0, h: 0.0 };
            return Layout {
                eye: Rect { x: w - (20.0 + pw) * s, y: (h - ph * s) / 2.0, w: pw * s, h: ph * s },
                title_top: (h - title.height()) / 2.0,
                title,
                text: fit("", Weight::Regular, 16.0, 1.0, 1.0),
                text_top: h,
                words_x: 20.0 * s,
                centered: false,
                countdown: nowhere,
                countdown_size: 0.0,
                buttons: vec![],
                label: 0.0,
            };
        }
        if v.popup {
            let title = fit(v.title, Weight::SemiBold, 20.0, 280.0, 50.0);
            let text = fit(v.text, Weight::Regular, 16.0, 336.0, 40.0);
            let title_top = 18.0 * s;
            return Layout {
                eye: Rect { x: w - 92.0 * s, y: h - 51.0 * s, w: 72.0 * s, h: 36.0 * s },
                text_top: title_top + title.height(),
                title,
                text,
                words_x: 22.0 * s,
                title_top,
                centered: false,
                countdown: Rect { x: w - 78.0 * s, y: 16.0 * s, w: 58.0 * s, h: 26.0 * s },
                countdown_size: 17.0 * s,
                buttons: row(22.0 * s, h - 50.0 * s, 15.0, 16.0, 34.0, 8.0),
                label: 15.0 * s,
            };
        }

        let title = fit(v.title, Weight::SemiBold, 59.0, 1280.0, 146.0);
        let text = fit(v.text, Weight::Regular, 34.0, 1280.0, 84.0);
        // One column, centred as a whole, so longer words push the rest apart evenly.
        let space = |f: &Fitted, after: f32| if f.lines.is_empty() { 0.0 } else { after * s };
        let (eye_h, count_h, button_h) = (208.0 * s, 48.0 * s, 64.0 * s);
        let words = title.height() + space(&title, 8.0) + text.height() + space(&text, 32.0);
        let total = eye_h + 40.0 * s + words + count_h + 34.0 * s + button_h;
        let top = (h - total) / 2.0;
        let title_top = top + eye_h + 40.0 * s;
        let text_top = title_top + title.height() + space(&title, 8.0);
        let count_top = title_top + words;
        let mut buttons = row(0.0, count_top + count_h + 34.0 * s, 25.0, 30.0, 64.0, 20.0);
        let row_width = buttons.last().map_or(0.0, |(_, r)| r.x + r.w);
        for (_, rect) in &mut buttons {
            rect.x += (w - row_width) / 2.0;
        }
        Layout {
            eye: Rect { x: w / 2.0 - 208.0 * s, y: top, w: 416.0 * s, h: eye_h },
            title,
            text,
            words_x: w / 2.0,
            title_top,
            text_top,
            centered: true,
            countdown: Rect { x: w / 2.0 - 300.0 * s, y: count_top, w: 600.0 * s, h: count_h },
            countdown_size: 34.0 * s,
            buttons,
            label: 25.0 * s,
        }
    }
}

/// Where the buttons are, for a window of this size.
pub fn buttons(width: u32, height: u32, view: &View) -> Vec<(ButtonId, Rect)> {
    Layout::new(width, height, view).buttons
}

fn label(id: ButtonId, popup: bool) -> &'static str {
    // The popup never has keyboard focus, so it does not advertise keys.
    match (id, popup) {
        (ButtonId::Snooze, false) => "Snooze (S)",
        (ButtonId::Skip, false) => "Skip (Esc)",
        (ButtonId::Snooze, true) => "Snooze",
        (ButtonId::Skip, true) => "Skip",
        (ButtonId::Hold, _) => "Hold to exit",
    }
}

/// Paints one part and returns the area that may have changed.
pub fn draw(buf: &mut [u32], width: u32, height: u32, view: &View, part: Part) -> Clip {
    let layout = Layout::new(width, height, view);
    let area = match part {
        Part::All => Rect { x: 0.0, y: 0.0, w: width as f32, h: height as f32 },
        Part::Eye => layout.eye,
        Part::Iris { from } => iris_area(layout.eye, from, view.gaze),
        Part::Countdown => layout.countdown,
        Part::Hold => layout.buttons.first().map_or(layout.countdown, |b| b.1),
    };
    let clip = Clip::around(area, width as usize, height as usize);
    let mut canvas = Canvas { buf, width: width as usize, height: height as usize, clip };
    canvas.background(view.background);
    if view.note == Some(Nudge::Posture) {
        canvas.person(layout.eye);
    } else {
        canvas.eye(layout.eye, view.eye_open, view.gaze, !view.popup);
    }

    let align = if layout.centered { 0.5 } else { 0.0 };
    for (words, top, weight) in [
        (&layout.title, layout.title_top, Weight::SemiBold),
        (&layout.text, layout.text_top, Weight::Regular),
    ] {
        for (n, line) in words.lines.iter().enumerate() {
            let middle = top + (n as f32 + 0.5) * words.size * LINE_HEIGHT;
            let at = (layout.words_x, middle);
            canvas.text(view.fonts, line, weight, words.size, at, align);
        }
    }

    if view.note.is_some() {
        return clip;
    }
    let c = layout.countdown;
    let (x, align) = if view.popup { (c.x + c.w, 1.0) } else { (c.x + c.w / 2.0, 0.5) };
    let left = countdown(view.seconds_left, view.popup);
    let at = (x, c.y + c.h / 2.0);
    canvas.text(view.fonts, &left, Weight::Regular, layout.countdown_size, at, align);

    for (id, rect) in &layout.buttons {
        let filled = if *id == ButtonId::Hold { view.hold_progress } else { 0.0 };
        canvas.button(*rect, filled);
        let at = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
        let words = label(*id, view.popup);
        canvas.text(view.fonts, words, Weight::Regular, layout.label, at, 0.5);
    }
    clip
}

/// How far a point is from the line between two others.
fn to_line((x, y): (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let length = (dx * dx + dy * dy).max(f32::EPSILON);
    let along = (((x - a.0) * dx + (y - a.1) * dy) / length).clamp(0.0, 1.0);
    (x - a.0 - along * dx).hypot(y - a.1 - along * dy)
}

fn iris_area(eye: Rect, from: (f32, f32), to: (f32, f32)) -> Rect {
    const REACH: f32 = 34.0;
    let unit = eye.w / 200.0;
    let side = |middle: f32, a: f32, b: f32| {
        let (low, high) = (middle + a.min(b) - REACH, middle + a.max(b) + REACH);
        (low * unit, (high - low) * unit)
    };
    let ((x, w), (y, h)) = (side(100.0, from.0, to.0), side(50.0, from.1, to.1));
    Rect { x: eye.x + x, y: eye.y + y, w, h }
}

/// Seconds alone for short breaks, minutes and seconds from one minute up.
fn countdown(seconds: u64, popup: bool) -> String {
    match (seconds, popup) {
        (60.., true) => format!("{}:{:02}", seconds / 60, seconds % 60),
        (60.., false) => format!("{}:{:02} left", seconds / 60, seconds % 60),
        (_, true) => format!("{seconds} s"),
        (1, false) => "1 second left".into(),
        (_, false) => format!("{seconds} seconds left"),
    }
}

/// Whole pixels that may be painted.
#[derive(Clone, Copy, Debug)]
pub struct Clip {
    pub left: usize,
    pub top: usize,
    pub right: usize,
    pub bottom: usize,
}

impl Clip {
    fn around(r: Rect, width: usize, height: usize) -> Clip {
        let limit = |v: f32, max: usize| (v.max(0.0) as usize).min(max);
        Clip {
            left: limit(r.x.floor(), width),
            top: limit(r.y.floor(), height),
            right: limit((r.x + r.w).ceil(), width),
            bottom: limit((r.y + r.h).ceil(), height),
        }
    }

    fn overlap(self, other: Clip) -> Clip {
        let (left, top) = (self.left.max(other.left), self.top.max(other.top));
        Clip {
            left,
            top,
            right: self.right.min(other.right).max(left),
            bottom: self.bottom.min(other.bottom).max(top),
        }
    }
}

struct Canvas<'a> {
    buf: &'a mut [u32],
    width: usize,
    height: usize,
    clip: Clip,
}

impl Canvas<'_> {
    /// Runs `f` on every paintable pixel in `r`, with the position of the pixel's centre.
    fn each(&mut self, r: Rect, mut f: impl FnMut(f32, f32, &mut u32)) {
        let c = self.clip.overlap(Clip::around(r, self.width, self.height));
        for y in c.top..c.bottom {
            let row = &mut self.buf[y * self.width + c.left..y * self.width + c.right];
            for (n, pixel) in row.iter_mut().enumerate() {
                f((c.left + n) as f32 + 0.5, y as f32 + 0.5, pixel);
            }
        }
    }

    fn background(&mut self, image: Option<&Image>) {
        let c = self.clip;
        let rows = (c.top..c.bottom).map(|y| y * self.width + c.left..y * self.width + c.right);
        let Some(image) = image else {
            rows.for_each(|row| self.buf[row].fill(BACKGROUND));
            return;
        };
        let w = image.width as usize;
        let columns: Vec<_> = stretch(image.width, self.width).take(c.right).skip(c.left).collect();
        let sources = stretch(image.height, self.height).skip(c.top);
        let mut line = vec![0; w];
        for (row, (top, bottom, down)) in rows.zip(sources) {
            for (x, pixel) in line.iter_mut().enumerate() {
                *pixel = mix(image.pixels[top * w + x], image.pixels[bottom * w + x], down);
            }
            for (pixel, (left, right, across)) in self.buf[row].iter_mut().zip(&columns) {
                *pixel = mix(line[*left], line[*right], *across);
            }
        }
    }

    /// An eye drawn on a 200 by 100 grid. Both lids are the curve `168 t (1 - t)`.
    fn eye(&mut self, r: Rect, open: f32, gaze: (f32, f32), glint: bool) {
        let unit = r.w / 200.0;
        self.each(r, |px, py, pixel| {
            let (x, y) = ((px - r.x) / unit, (py - r.y) / unit - 50.0);
            let t = (x - 4.0) / 192.0;
            if !(0.0..=1.0).contains(&t) {
                return;
            }
            let lid = 168.0 * t * (1.0 - t);
            if y.abs() > lid + 6.0 {
                return; // clearly outside, and this runs for every pixel of every blink
            }
            let slope = 168.0 * (1.0 - 2.0 * t) / 192.0;
            // Distances are in pixels, so half a pixel either side gives soft edges.
            let cover = |inside: f32| (inside * unit + 0.5).clamp(0.0, 1.0);
            let circle = |cx: f32, cy: f32, radius: f32| {
                cover(radius - (x - gaze.0 - cx).hypot(y - gaze.1 - cy))
            };

            let shown = cover((lid * open - y.abs()) / (slope * open).hypot(1.0));
            if shown > 0.0 {
                // The last sliver is plain, or the dark pupil would look like a gap in it.
                let detail = ((open - 0.04) * 8.0).clamp(0.0, 1.0);
                let mut color = blend(EYE_WHITE, IRIS, circle(100.0, 0.0, 33.0) * detail);
                color = blend(color, PUPIL, circle(100.0, 0.0, 15.0) * detail);
                if glint {
                    color = blend(color, GLINT, circle(111.0, -11.0, 6.0) * detail);
                }
                *pixel = blend(*pixel, color, shown);
            }
            if y > 0.0 {
                let line = cover(1.5 - (y - lid).abs() / slope.hypot(1.0));
                *pixel = blend(*pixel, LOWER_LID, line);
            }
        });
    }

    /// Someone sitting upright on a chair, from the side, on a 100 by 100 grid.
    fn person(&mut self, r: Rect) {
        let unit = r.w / 100.0;
        for (color, radius, points) in PERSON {
            self.each(r, |px, py, pixel| {
                let (x, y) = ((px - r.x) / unit, (py - r.y) / unit);
                let lines = points.windows(2).map(|p| to_line((x, y), p[0], p[1]));
                let distance = lines.fold(f32::MAX, f32::min);
                let cover = ((radius - distance) * unit + 0.5).clamp(0.0, 1.0);
                *pixel = blend(*pixel, *color, cover);
            });
        }
    }

    /// A pill that lightens what is behind it, more strongly up to `filled`.
    fn button(&mut self, r: Rect, filled: f32) {
        let radius = r.h / 2.0;
        let edge = r.x + r.w * filled;
        self.each(r, |x, y, pixel| {
            let nearest = x.clamp(r.x + radius, (r.x + r.w - radius).max(r.x + radius));
            let distance = (x - nearest).hypot(y - r.y - radius);
            let cover = (radius - distance + 0.5).clamp(0.0, 1.0);
            let extra = (edge - x + 0.5).clamp(0.0, 1.0) * BUTTON_FILL;
            *pixel = blend(*pixel, WHITE, cover * (BUTTON + extra));
        });
    }

    /// One line, vertically centred at `y`. `align` is 0.0 for left, 0.5 centre, 1.0 right.
    fn text(
        &mut self,
        fonts: &Fonts,
        text: &str,
        weight: Weight,
        size: f32,
        (x, y): (f32, f32),
        align: f32,
    ) {
        if y + size < self.clip.top as f32 || y - size > self.clip.bottom as f32 {
            return;
        }
        let start = (x - fonts.width(text, weight, size) * align, y + size * 0.33);
        fonts.outline(text, weight, size, start, |glyph| {
            let bounds = glyph.px_bounds();
            glyph.draw(|gx, gy, coverage| {
                let px = bounds.min.x as i32 + gx as i32;
                let py = bounds.min.y as i32 + gy as i32;
                let c = self.clip;
                if (c.left as i32..c.right as i32).contains(&px)
                    && (c.top as i32..c.bottom as i32).contains(&py)
                {
                    let pixel = &mut self.buf[py as usize * self.width + px as usize];
                    *pixel = blend(*pixel, TEXT, coverage.clamp(0.0, 1.0));
                }
            });
        });
    }
}

fn blend(a: u32, b: u32, amount: f32) -> u32 {
    mix(a, b, (amount * 256.0) as u32)
}

/// Moves from `a` to `b` by `amount` out of 256, all channels at once.
fn mix(a: u32, b: u32, amount: u32) -> u32 {
    let part = |mask: u32| ((a & mask) * (256 - amount) + (b & mask) * amount) >> 8 & mask;
    part(0xFF00FF) | part(0x00FF00)
}

/// For each target position: two source positions and how far between them, out of 256.
fn stretch(from: u32, to: usize) -> impl Iterator<Item = (usize, usize, u32)> {
    let last = from.saturating_sub(1) as f32;
    let ratio = from as f32 / to as f32;
    (0..to).map(move |i| {
        let position = ((i as f32 + 0.5) * ratio - 0.5).clamp(0.0, last);
        let first = position as usize;
        (first, (first + 1).min(last as usize), (position.fract() * 256.0) as u32)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Width, height, and whether it is the popup.
    const SIZES: [(u32, u32, bool); 7] = [
        (380, 180, true),
        (760, 360, true),
        (800, 600, false),
        (1920, 1080, false),
        (1080, 1920, false),
        (3440, 1440, false),
        (3840, 2160, false),
    ];
    const TITLE: &str = "Look at something 20 feet (6\u{a0}m) away";

    fn view(fonts: &Fonts) -> View<'_> {
        View {
            background: None,
            fonts,
            title: TITLE,
            text: "Blink slowly",
            popup: false,
            strict: false,
            snooze: true,
            note: None,
            seconds_left: 14,
            hold_progress: 0.0,
            eye_open: 1.0,
            gaze: (0.0, 0.0),
        }
    }
    fn paint(width: u32, height: u32, v: &View) -> Vec<u32> {
        let mut buf = vec![0; (width * height) as usize];
        draw(&mut buf, width, height, v, Part::All);
        buf
    }

    #[test]
    fn nothing_overlaps_or_leaves_the_window() {
        let long = "看看远处 and rest a while. ".repeat(7);
        let long: String = long.chars().take(120).collect();
        let fonts = Fonts::for_text(&long);
        for (w, h, popup) in SIZES {
            for strict in [false, true] {
                for (title, text) in [(TITLE, "Blink slowly"), (&long, &long), ("", ""), ("", "x")]
                {
                    let v = View { popup, strict, title, text, ..view(&fonts) };
                    let l = Layout::new(w, h, &v);
                    let name = format!("{w}x{h} strict {strict} {:?}", l.title.lines);
                    let words = |f: &Fitted, y| {
                        let wide = |line: &String| fonts.width(line, Weight::SemiBold, f.size);
                        let w = f.lines.iter().map(wide).fold(0.0, f32::max);
                        let x = l.words_x - if l.centered { w / 2.0 } else { 0.0 };
                        Rect { x, y, w, h: f.height() }
                    };
                    let mut boxes =
                        vec![l.eye, words(&l.title, l.title_top), words(&l.text, l.text_top)];
                    boxes.push(l.countdown);
                    boxes.extend(l.buttons.iter().map(|b| b.1));
                    boxes.retain(|r| r.w * r.h > 0.0);
                    for (n, a) in boxes.iter().enumerate() {
                        assert!(a.x >= 0.0 && a.y >= 0.0, "{name}: {a:?}");
                        assert!(a.x + a.w <= w as f32 && a.y + a.h <= h as f32, "{name}: {a:?}");
                        for b in &boxes[n + 1..] {
                            let apart = a.x + a.w <= b.x + 0.1
                                || b.x + b.w <= a.x + 0.1
                                || a.y + a.h <= b.y + 0.1
                                || b.y + b.h <= a.y + 0.1;
                            assert!(apart, "{name}: {a:?} touches {b:?}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn small_reminders_fit_and_have_no_buttons() {
        let long = "看看远处 and sit up. ".repeat(8);
        for title in ["Blink a few times", &long[..], ""] {
            let fonts = Fonts::for_text(title);
            for scale in [1, 2, 3] {
                let (w, h) = (NOTE.0 as u32 * scale, NOTE.1 as u32 * scale);
                for note in [Nudge::Blink, Nudge::Posture] {
                    let v = View { title, note: Some(note), popup: true, ..view(&fonts) };
                    let l = Layout::new(w, h, &v);
                    assert!(l.title_top >= 0.0 && l.title.height() <= h as f32, "{title}");
                    let wide = |line: &String| fonts.width(line, Weight::SemiBold, l.title.size);
                    assert!(
                        l.title.lines.iter().all(|t| l.words_x + wide(t) <= l.eye.x),
                        "{title}"
                    );
                    assert!(buttons(w, h, &v).is_empty());
                    let blank = View { title: "", ..v };
                    let (l, pixels) = (Layout::new(w, h, &blank), paint(w, h, &blank));
                    let drawn = |i: &usize| pixels[*i] != BACKGROUND;
                    let places: Vec<_> = (0..pixels.len()).filter(drawn).collect();
                    assert!(!places.is_empty());
                    for i in places {
                        let (x, y) = (i % w as usize, i / w as usize);
                        assert!(l.eye.contains(x as f32 + 0.5, y as f32 + 0.5), "{note:?} {x},{y}");
                    }
                }
            }
        }
    }

    #[test]
    fn the_posture_note_shows_a_person_who_does_not_blink() {
        let fonts = Fonts::for_text("");
        let note = |note, eye_open| {
            let v = View { title: "", note: Some(note), popup: true, eye_open, ..view(&fonts) };
            paint(NOTE.0 as u32, NOTE.1 as u32, &v)
        };
        assert!(note(Nudge::Posture, 1.0) != note(Nudge::Blink, 1.0), "same picture");
        assert!(note(Nudge::Posture, 1.0) == note(Nudge::Posture, 0.04), "blinks");
    }

    #[test]
    fn strict_only_offers_hold() {
        let fonts = Fonts::for_text("");
        let ids = |strict| {
            let found = buttons(800, 600, &View { strict, ..view(&fonts) });
            found.iter().map(|b| b.0).collect::<Vec<_>>()
        };
        let used_up = buttons(800, 600, &View { snooze: false, ..view(&fonts) });
        assert_eq!((used_up.len(), used_up[0].0), (1, ButtonId::Skip));
        assert_eq!(ids(true), [ButtonId::Hold]);
        assert_eq!(ids(false), [ButtonId::Snooze, ButtonId::Skip]);
    }

    #[test]
    fn repainting_a_part_equals_painting_everything() {
        let pixels = (0..200 * 113).map(|i| (i * 7919) as u32 & 0x3F3F3F).collect();
        let image = Image { width: 200, height: 113, pixels };
        let fonts = Fonts::for_text("");
        for (width, height, popup) in [(800, 450, false), (380, 180, true)] {
            let strict = View { popup, strict: true, ..view(&fonts) };
            let before = View { background: (!popup).then_some(&image), ..strict };
            for (part, after) in [
                (Part::Eye, View { eye_open: 0.3, ..before }),
                (Part::Eye, View { gaze: (-46.0, 16.0), ..before }),
                (Part::Iris { from: before.gaze }, View { gaze: (-46.0, 16.0), ..before }),
                (Part::Iris { from: before.gaze }, View { gaze: (3.0, -2.0), ..before }),
                (Part::Countdown, View { seconds_left: 9, ..before }),
                (Part::Hold, View { hold_progress: 0.4, ..before }),
            ] {
                let mut buf = paint(width, height, &before);
                assert!(buf != paint(width, height, &after), "{part:?} should change something");
                let old = buf.clone();
                let c = draw(&mut buf, width, height, &after, part);
                assert!(buf == paint(width, height, &after), "{part:?}, popup {popup}");
                let changed = (0..buf.len()).filter(|i| buf[*i] != old[*i]);
                for (x, y) in changed.map(|i| (i % width as usize, i / width as usize)) {
                    let reported = (c.left..c.right).contains(&x) && (c.top..c.bottom).contains(&y);
                    assert!(reported, "{x},{y} is outside {c:?}");
                }
            }
        }
    }

    #[test]
    fn eye_closes() {
        let fonts = Fonts::for_text("");
        let iris = |eye_open| {
            let buf = paint(1600, 900, &View { eye_open, ..view(&fonts) });
            buf.iter().filter(|p| **p == IRIS).count()
        };
        let (open, half, shut) = (iris(1.0), iris(0.5), iris(0.04));
        assert!(open > half && half > shut * 4, "{open} {half} {shut}");
    }

    #[test]
    fn shut_eye_is_an_unbroken_line() {
        let fonts = Fonts::for_text("");
        let v = View { eye_open: 0.04, ..view(&fonts) };
        let buf = paint(1600, 900, &v);
        let eye = Layout::new(1600, 900, &v).eye;
        let row = (eye.y + eye.h / 2.0) as usize * 1600;
        let (from, to) = (row + eye.x as usize + 60, row + (eye.x + eye.w) as usize - 60);
        assert!(buf[from..to].iter().all(|p| *p == EYE_WHITE));
    }

    #[test]
    fn tiny_windows_do_not_crash() {
        let fonts = Fonts::for_text("");
        for popup in [false, true] {
            for (w, h) in [(1, 1), (3, 200), (200, 3)] {
                paint(w, h, &View { popup, ..view(&fonts) });
            }
        }
    }

    #[test]
    fn countdown_words() {
        for (seconds, full, popup) in [
            (0, "0 seconds left", "0 s"),
            (1, "1 second left", "1 s"),
            (59, "59 seconds left", "59 s"),
            (60, "1:00 left", "1:00"),
            (299, "4:59 left", "4:59"),
        ] {
            assert_eq!(countdown(seconds, false), full);
            assert_eq!(countdown(seconds, true), popup);
        }
    }

    #[test]
    fn background_is_scaled_to_fill() {
        let image = Image { width: 2, height: 1, pixels: vec![0x101010, 0x505050] };
        let fonts = Fonts::for_text("");
        let buf = paint(800, 600, &View { background: Some(&image), ..view(&fonts) });
        assert_eq!((buf[0], buf[799]), (0x101010, 0x505050));
        let row = &buf[..800];
        assert!(row.windows(2).all(|p| p[0] <= p[1]), "should blend smoothly");
    }
}
