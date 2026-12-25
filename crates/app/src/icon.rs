//! The eye in the tray or menu bar.

/// An eye, as straight-alpha RGBA rows from the top. Dimmed while breaks are not counting down.
pub fn icon_rgba(size: u32, dimmed: bool) -> Vec<u8> {
    const SAMPLES: u32 = 4;
    let (eye, alpha) = if dimmed { ([0x8A, 0x94, 0x90], 170) } else { ([0x35, 0xB3, 0x84], 255) };
    let pupil = [0x0E, 0x2A, 0x20];
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let (mut inside, mut dark) = (0, 0);
            for s in 0..SAMPLES * SAMPLES {
                let at = |pixel: u32, sample: u32| {
                    (pixel as f32 + (sample as f32 + 0.5) / SAMPLES as f32) / size as f32 - 0.5
                };
                let (dx, dy) = (at(x, s % SAMPLES), at(y, s / SAMPLES));
                // The lids are two circles that overlap in an almond shape.
                if dx * dx + (dy.abs() + 0.19).powi(2) <= 0.53 * 0.53 {
                    inside += 1;
                    dark += u32::from(dx * dx + dy * dy <= 0.18 * 0.18);
                }
            }
            for (a, b) in eye.into_iter().zip(pupil) {
                let mixed = (a * (inside - dark) + b * dark).checked_div(inside);
                out.push(mixed.unwrap_or(0) as u8);
            }
            out.push((alpha * inside / (SAMPLES * SAMPLES)) as u8);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_has_right_size_and_a_clear_corner() {
        for size in [16, 20, 24, 32, 48] {
            let icon = icon_rgba(size, false);
            assert_eq!(icon.len() as u32, size * size * 4);
            assert_eq!(icon[3], 0, "corner should be transparent");
            assert!(icon.chunks(4).any(|p| p[3] == 255));
        }
        assert_ne!(icon_rgba(32, false), icon_rgba(32, true));
    }
}
