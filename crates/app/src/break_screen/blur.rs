/// Pixels are 0x00RRGGBB, row by row from the top.
#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u32>,
}

/// The colour of the break screen, and the tint over the blurred desktop.
pub const BACKGROUND: u32 = 0x172B3D;

const SHRINK: usize = 4;

/// A quarter-size, blurred copy, tinted 85% towards `BACKGROUND` so light text stays readable.
pub fn blurred(src: &Image) -> Image {
    let (sw, sh) = (src.width as usize, src.height as usize);
    let (w, h) = (sw.div_ceil(SHRINK), sh.div_ceil(SHRINK));
    let radius = (w.max(h) / 100).max(1);
    let mut out = vec![0; w * h];
    for shift in [16, 8, 0] {
        let mut plane = shrink(src, shift, w, h);
        let mut other = vec![0.0; w * h];
        for _ in 0..3 {
            for y in 0..h {
                blur_line(&plane, &mut other, y * w, 1, w, radius);
            }
            for x in 0..w {
                blur_line(&other, &mut plane, x, w, h, radius);
            }
        }
        let tint = (BACKGROUND >> shift & 0xFF) as f32 * 0.85;
        for (pixel, value) in out.iter_mut().zip(plane) {
            *pixel |= ((value * 0.15 + tint).round() as u32).min(255) << shift;
        }
    }
    Image { width: w as u32, height: h as u32, pixels: out }
}

/// Darkens a picture just enough for light text to stay readable on it.
pub fn tinted(mut picture: Image) -> Image {
    for pixel in &mut picture.pixels {
        let part = |mask: u32| ((*pixel & mask) * 70 + (BACKGROUND & mask) * 186) >> 8 & mask;
        *pixel = part(0xFF00FF) | part(0x00FF00);
    }
    picture
}

/// Averages each block of source pixels for one colour channel.
fn shrink(src: &Image, shift: u32, w: usize, h: usize) -> Vec<f32> {
    let (sw, sh) = (src.width as usize, src.height as usize);
    let mut out = Vec::with_capacity(w * h);
    for y in 0..h {
        let rows = y * SHRINK..((y + 1) * SHRINK).min(sh);
        for x in 0..w {
            let columns = x * SHRINK..((x + 1) * SHRINK).min(sw);
            let count = rows.len() * columns.len();
            let sum: u32 = rows
                .clone()
                .flat_map(|r| &src.pixels[r * sw + columns.start..r * sw + columns.end])
                .map(|p| p >> shift & 0xFF)
                .sum();
            out.push(sum as f32 / count as f32);
        }
    }
    out
}

/// Box-blurs one row or column with a running sum. Edges repeat the nearest pixel.
fn blur_line(src: &[f32], dst: &mut [f32], start: usize, step: usize, len: usize, radius: usize) {
    let at = |i: isize| src[start + i.clamp(0, len as isize - 1) as usize * step];
    let r = radius as isize;
    let size = (2 * radius + 1) as f32;
    let mut sum: f32 = (-r..=r).map(at).sum();
    for i in 0..len as isize {
        dst[start + i as usize * step] = sum / size;
        sum += at(i + r + 1) - at(i - r);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(width: u32, height: u32, f: impl Fn(u32) -> u32) -> Image {
        let pixels = (0..width * height).map(|i| f(i % width)).collect();
        Image { width, height, pixels }
    }

    #[test]
    fn blur_softens_edges() {
        let out = blurred(&image(400, 80, |x| if x < 200 { 0 } else { 0xFFFFFF }));
        assert_eq!((out.width, out.height), (100, 20));
        let row = &out.pixels[1000..1100];
        assert!(row.windows(2).all(|p| p[0] <= p[1]), "brightness should only rise");
        let between = row.iter().filter(|p| **p != row[0] && **p != row[99]).count();
        assert!(between >= 4, "only {between} in-between pixels");
    }

    #[test]
    fn flat_stays_flat_and_is_tinted() {
        let out = blurred(&image(64, 64, |_| 0xFFFFFF));
        assert!(out.pixels.iter().all(|p| *p == out.pixels[0]));
        // 15% of 255 plus 85% of 0x17, 0x2B and 0x3D.
        for (shift, expected) in [(16, 58), (8, 75), (0, 90)] {
            let channel = (out.pixels[0] >> shift & 0xFF) as i32;
            assert!((channel - expected).abs() <= 2, "{channel} is not near {expected}");
        }
    }

    #[test]
    fn text_stays_readable_on_any_picture() {
        // Contrast of the words (0xDBE4E9) with a white picture, by the usual accessibility rule.
        let light = |c: u32| {
            let part =
                |shift: u32| (((c >> shift & 0xFF) as f32 / 255.0 + 0.055) / 1.055).powf(2.4);
            0.2126 * part(16) + 0.7152 * part(8) + 0.0722 * part(0)
        };
        let out = tinted(image(4, 4, |_| 0xFFFFFF)).pixels[0];
        let contrast = (light(0xDBE4E9) + 0.05) / (light(out) + 0.05);
        assert!(contrast >= 4.5, "{contrast} on {out:06x}");
    }

    #[test]
    fn odd_and_tiny_sizes_work() {
        assert_eq!(blurred(&image(1, 1, |_| 0)).pixels.len(), 1);
        let out = blurred(&image(401, 3, |_| 0xFF0000));
        assert_eq!((out.width, out.height, out.pixels.len()), (101, 1, 101));
        assert!(out.pixels.iter().all(|p| *p == out.pixels[0]));
    }
}
