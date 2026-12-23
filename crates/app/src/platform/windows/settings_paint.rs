//! Draws the settings window's cards, switches and choices with soft edges, which Windows' own
//! drawing functions do not have. The controls themselves are standard ones, so the keyboard and
//! screen readers work as usual.
use super::wide;
use std::{mem::zeroed, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    UI::{Accessibility::*, WindowsAndMessaging::*},
};

/// Colours as 0x00BBGGRR.
#[derive(Clone, Copy)]
pub struct Palette {
    pub page: u32,
    pub card: u32,
    /// Between rows and around cards.
    pub line: u32,
    /// Around text boxes and switches that are off.
    pub edge: u32,
    pub text: u32,
    pub muted: u32,
    pub disabled: u32,
    pub accent: u32,
    pub on_accent: u32,
    /// Behind the name of the open page.
    pub chosen: u32,
}

pub fn palette() -> Palette {
    if high_contrast() {
        // SAFETY: no preconditions.
        let of = |c| unsafe { GetSysColor(c) };
        let text = of(COLOR_WINDOWTEXT);
        let window = of(COLOR_WINDOW);
        return Palette {
            page: window,
            card: window,
            line: text,
            edge: text,
            text,
            muted: text,
            disabled: of(COLOR_GRAYTEXT),
            accent: of(COLOR_HIGHLIGHT),
            on_accent: of(COLOR_HIGHLIGHTTEXT),
            chosen: window,
        };
    }
    Palette {
        page: 0xF8F5F2,
        card: 0xFFFFFF,
        line: 0xEBE6E1,
        edge: 0x938579,
        text: 0x1F1B18,
        muted: 0x6B5F55,
        disabled: 0xA79D94,
        accent: 0x82592F,
        on_accent: 0xFFFFFF,
        chosen: 0xEBE2DA,
    }
}

fn high_contrast() -> bool {
    // SAFETY: the size is set as required.
    unsafe {
        let mut info: HIGHCONTRASTW = zeroed();
        info.cbSize = size_of::<HIGHCONTRASTW>() as u32;
        let size = info.cbSize;
        SystemParametersInfoW(SPI_GETHIGHCONTRAST, size, (&raw mut info).cast(), 0);
        info.dwFlags & HCF_HIGHCONTRASTON != 0
    }
}

/// A rectangle with round corners, in pixels.
#[derive(Clone, Copy)]
pub struct Shape {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub radius: i32,
    pub color: u32,
}

impl Shape {
    pub fn inset(self, by: i32, color: u32) -> Shape {
        Shape {
            x: self.x + by,
            y: self.y + by,
            w: self.w - 2 * by,
            h: self.h - 2 * by,
            radius: (self.radius - by).max(0),
            color,
        }
    }

    /// Whether a row is in the straight part of the shape (`true`) or misses it (`false`). Nothing
    /// for rows with round corners.
    fn part(&self, y: i32) -> Option<bool> {
        if y < self.y || y >= self.y + self.h {
            return Some(false);
        }
        let straight = self.y + self.radius..self.y + self.h - self.radius;
        straight.contains(&y).then_some(true)
    }

    /// How much of a pixel is covered, from 0.0 to 1.0.
    fn cover(&self, x: i32, y: i32) -> f32 {
        let from_middle = |at: i32, start: i32, size: i32| {
            let half = size as f32 / 2.0;
            (at as f32 + 0.5 - start as f32 - half).abs() - half + self.radius as f32
        };
        let (dx, dy) = (from_middle(x, self.x, self.w), from_middle(y, self.y, self.h));
        let outside = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0);
        (self.radius as f32 - outside + 0.5).clamp(0.0, 1.0)
    }
}

pub unsafe fn fill(dc: HDC, area: &RECT, color: u32) {
    unsafe {
        // This brush belongs to Windows and takes the colour set here.
        SetDCBrushColor(dc, color);
        FillRect(dc, area, GetStockObject(DC_BRUSH));
    }
}

/// Paints the area around the shapes with `back`, then the shapes from first to last.
pub unsafe fn shapes(dc: HDC, back: u32, list: &[Shape]) {
    let Some(first) = list.first() else { return };
    let all =
        RECT { left: first.x, top: first.y, right: first.x + first.w, bottom: first.y + first.h };
    // Controls ask for the part of the page behind them, which most cards are not in.
    // SAFETY: works with any surface.
    if unsafe { RectVisible(dc, &all) } == 0 {
        return;
    }
    let pixels = render(back, list);
    // SAFETY: the picture has exactly the size that is given.
    unsafe {
        let mut info: BITMAPINFO = zeroed();
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: first.w,
            biHeight: -first.h, // negative: first row is the top
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..zeroed()
        };
        let (w, h) = (first.w as u32, first.h as u32);
        let bits = pixels.as_ptr().cast();
        SetDIBitsToDevice(dc, first.x, first.y, w, h, 0, 0, 0, h, bits, &info, DIB_RGB_COLORS);
    }
}

/// The picture is as large as the first shape.
fn render(back: u32, list: &[Shape]) -> Vec<u32> {
    let Some(first) = list.first() else { return vec![] };
    let width = first.w.max(0) as usize;
    let mut picture = Vec::with_capacity(width * first.h.max(0) as usize);
    for y in first.y..first.y + first.h {
        if y > first.y && repeats(list, y) {
            picture.extend_from_within(picture.len() - width..);
        } else {
            picture.extend(row(back, list, y));
        }
    }
    picture
}

fn row(back: u32, list: &[Shape], y: i32) -> impl Iterator<Item = u32> + '_ {
    let Shape { x, w, .. } = list[0];
    (x..x + w).map(move |x| {
        let color = list.iter().fold(back, |under, s| mix(under, s.color, s.cover(x, y)));
        // Pictures have red and blue the other way round.
        color & 0x00FF00 | (color & 0xFF) << 16 | color >> 16 & 0xFF
    })
}

/// Whether a row looks like the one above it, as most rows of a large card do. Working out every
/// pixel of a page takes long enough to see.
fn repeats(list: &[Shape], y: i32) -> bool {
    list.iter().all(|s| s.part(y).is_some_and(|part| s.part(y - 1) == Some(part)))
}

fn mix(under: u32, over: u32, amount: f32) -> u32 {
    if amount <= 0.0 || amount >= 1.0 {
        return if amount <= 0.0 { under } else { over };
    }
    let part = |shift: u32| {
        let (a, b) = ((under >> shift & 0xFF) as f32, (over >> shift & 0xFF) as f32);
        ((a + (b - a) * amount).round() as u32) << shift
    };
    part(0) | part(8) | part(16)
}

pub unsafe fn text(dc: HDC, words: &str, font: HFONT, color: u32, mut area: RECT) {
    // SAFETY: the text ends with a zero.
    unsafe {
        let old = SelectObject(dc, font);
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, color);
        let flags = DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS;
        DrawTextW(dc, wide(words).as_ptr(), -1, &mut area, flags);
        SelectObject(dc, old);
    }
}

/// How a switch or choice looks now.
pub struct Look {
    pub on: bool,
    pub enabled: bool,
    /// Only while someone uses the keyboard.
    pub focus: bool,
}

/// Draws a row with a switch: its name, a short explanation, and the switch on the right.
pub unsafe fn switch(
    dc: HDC,
    r: RECT,
    words: &str,
    look: &Look,
    fonts: (HFONT, HFONT),
    px: impl Fn(i32) -> i32,
) {
    let c = palette();
    let (name, about) = words.split_once('\n').unwrap_or((words, ""));
    // SAFETY: drawing on the given surface.
    unsafe {
        background(dc, r, look, &px);
        let (w, h) = (px(40), px(20));
        let (x, y) = (r.right - px(13) - w, r.top + (r.bottom - r.top - h) / 2);
        let edge = if look.enabled { c.edge } else { c.disabled };
        let color = if look.on && look.enabled { c.accent } else { edge };
        let track = Shape { x, y, w, h, radius: h / 2, color };
        let (gap, size) = (px(4), h - 2 * px(4));
        let at = if look.on { x + w - gap - size } else { x + gap };
        let knob = Shape { x: at, y: y + gap, w: size, h: size, radius: size / 2, color };
        if look.on {
            shapes(dc, c.card, &[track, Shape { color: c.on_accent, ..knob }]);
        } else {
            shapes(dc, c.card, &[track, track.inset(px(1).max(1), c.card), knob]);
        }

        let (color, muted) =
            if look.enabled { (c.text, c.muted) } else { (c.disabled, c.disabled) };
        let line = RECT { left: r.left + px(13), right: x - px(12), ..r };
        if about.is_empty() {
            text(dc, name, fonts.0, color, line);
        } else {
            let middle = r.top + (r.bottom - r.top) / 2;
            let upper = RECT { top: middle - px(20), bottom: middle, ..line };
            let lower = RECT { top: middle + px(1), bottom: middle + px(19), ..line };
            text(dc, name, fonts.0, color, upper);
            text(dc, about, fonts.1, muted, lower);
        }
    }
}

/// Draws a round button and its name.
pub unsafe fn choice(
    dc: HDC,
    r: RECT,
    words: &str,
    look: &Look,
    font: HFONT,
    px: impl Fn(i32) -> i32,
) {
    let c = palette();
    // SAFETY: drawing on the given surface.
    unsafe {
        background(dc, r, look, &px);
        let size = px(18);
        let (x, y) = (r.left + px(6), r.top + (r.bottom - r.top - size) / 2);
        let color = if look.on { c.accent } else { c.edge };
        let ring = Shape { x, y, w: size, h: size, radius: size / 2, color };
        let inner =
            if look.on { ring.inset(px(5), c.on_accent) } else { ring.inset(px(1).max(1), c.card) };
        shapes(dc, c.card, &[ring, inner]);
        text(dc, words, font, c.text, RECT { left: x + size + px(10), ..r });
    }
}

unsafe fn background(dc: HDC, r: RECT, look: &Look, px: &impl Fn(i32) -> i32) {
    let c = palette();
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    // SAFETY: drawing on the given surface.
    unsafe {
        if look.focus {
            let all = Shape { x: r.left, y: r.top, w, h, radius: px(5), color: c.accent };
            shapes(dc, c.card, &[all, all.inset(px(2).max(1), c.card)]);
        } else {
            fill(dc, &r, c.card);
        }
    }
}

/// Whether the outline of the focus should show. Windows hides it from people who use a mouse.
pub unsafe fn shows_focus(window: HWND) -> bool {
    // SAFETY: works with any window.
    unsafe { SendMessageW(window, WM_QUERYUISTATE, 0, 0) as u32 & UISF_HIDEFOCUS == 0 }
}

/// Keeps `null_mut` handles from being used before the fonts exist.
pub const NO_FONTS: [HFONT; 4] = [null_mut(); 4];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes_have_round_soft_corners() {
        let s = Shape { x: 5, y: 5, w: 40, h: 20, radius: 10, color: 0xFFFFFF };
        let picture = render(0, &[s]);
        assert_eq!(picture.len(), 800);
        assert_eq!((picture[0], picture[10 * 40 + 20]), (0, 0xFFFFFF));
        assert!(picture.iter().any(|p| *p != 0 && *p != 0xFFFFFF), "no soft edge");
        let square = render(0, &[Shape { radius: 0, ..s }]);
        assert!(square.iter().all(|p| *p == 0xFFFFFF));
    }

    #[test]
    fn equal_rows_are_worked_out_once() {
        let card = Shape { x: 3, y: 5, w: 90, h: 400, radius: 14, color: 0xEBE6E1 };
        let knob = Shape { x: 20, y: 100, w: 24, h: 24, radius: 12, color: 0x82592F };
        let list = [card, card.inset(2, 0xFFFFFF), knob, Shape { radius: 0, y: 200, ..knob }];
        let new_rows = (card.y..card.y + card.h).filter(|y| !repeats(&list, *y)).count();
        assert!(new_rows < 70, "{new_rows}");
        let mut slow = vec![];
        for y in card.y..card.y + card.h {
            slow.extend(row(0xF8F5F2, &list, y));
        }
        assert!(render(0xF8F5F2, &list) == slow, "the picture changed");
    }

    #[test]
    fn words_are_readable() {
        let light = |c: u32| {
            let part = |s: u32| (((c >> s & 0xFF) as f32 / 255.0 + 0.055) / 1.055).powf(2.4);
            0.2126 * part(0) + 0.7152 * part(8) + 0.0722 * part(16)
        };
        let contrast = |a: u32, b: u32| {
            let (a, b) = (light(a) + 0.05, light(b) + 0.05);
            a.max(b) / a.min(b)
        };
        let c = palette();
        for (over, under, least) in [
            (c.text, c.card, 7.0),
            (c.muted, c.card, 4.5),
            (c.muted, c.page, 4.5),
            (c.text, c.chosen, 4.5),
            (c.edge, c.card, 3.0),
            (c.accent, c.card, 3.0),
        ] {
            assert!(contrast(over, under) >= least, "{over:06x} on {under:06x}");
        }
    }
}
