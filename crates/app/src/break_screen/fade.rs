use std::time::Duration;

pub const IN: Duration = Duration::from_millis(1500);
pub const OUT: Duration = Duration::from_millis(400);

/// Window opacity `elapsed` after the break appears.
pub fn fade_in(elapsed: Duration, animate: bool) -> u8 {
    if !animate {
        return 255;
    }
    (smoothstep(elapsed, IN) * 255.0).round() as u8
}

/// Window opacity `elapsed` after the break ends.
pub fn fade_out(elapsed: Duration, animate: bool) -> u8 {
    if !animate {
        return 0;
    }
    255 - (smoothstep(elapsed, OUT) * 255.0).round() as u8
}

fn smoothstep(elapsed: Duration, total: Duration) -> f32 {
    let x = (elapsed.as_secs_f32() / total.as_secs_f32()).min(1.0);
    x * x * (3.0 - 2.0 * x)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fade_in_is_smooth() {
        let steps: Vec<u8> =
            (0..=100).map(|n| fade_in(Duration::from_millis(16 * n), true)).collect();
        assert_eq!((steps[0], steps[94], steps[100]), (0, 255, 255));
        for pair in steps.windows(2) {
            assert!(pair[1] >= pair[0] && pair[1] - pair[0] <= 5, "{pair:?}");
        }
    }

    #[test]
    fn fade_out_ends_clear() {
        let steps: Vec<u8> =
            (0..=30).map(|n| fade_out(Duration::from_millis(16 * n), true)).collect();
        assert_eq!((steps[0], steps[25], steps[30]), (255, 0, 0));
        assert!(steps.windows(2).all(|pair| pair[1] <= pair[0]));
    }

    #[test]
    fn no_animation_is_instant() {
        assert_eq!(fade_in(Duration::ZERO, false), 255);
        assert_eq!(fade_out(Duration::ZERO, false), 0);
    }
}
