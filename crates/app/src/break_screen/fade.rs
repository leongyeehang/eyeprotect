use std::time::Duration;

// A soft fade is not movement, so it also runs when Windows animations are off.
pub const IN: Duration = Duration::from_millis(1500);
pub const OUT: Duration = Duration::from_millis(400);

/// Window opacity `elapsed` after the break appears.
pub fn fade_in(elapsed: Duration) -> u8 {
    (smoothstep(elapsed, IN) * 255.0).round() as u8
}

/// Window opacity `elapsed` after the break ends.
pub fn fade_out(elapsed: Duration) -> u8 {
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
        let steps: Vec<u8> = (0..=100).map(|n| fade_in(Duration::from_millis(16 * n))).collect();
        assert_eq!((steps[0], steps[94], steps[100]), (0, 255, 255));
        for pair in steps.windows(2) {
            assert!(pair[1] >= pair[0] && pair[1] - pair[0] <= 5, "{pair:?}");
        }
    }

    #[test]
    fn fade_out_ends_clear() {
        let steps: Vec<u8> = (0..=30).map(|n| fade_out(Duration::from_millis(16 * n))).collect();
        assert_eq!((steps[0], steps[25], steps[30]), (255, 0, 0));
        assert!(steps.windows(2).all(|pair| pair[1] <= pair[0]));
    }

    #[test]
    fn is_half_way_in_the_middle() {
        let halfway = fade_in(IN / 2);
        assert!((100..=155).contains(&halfway), "{halfway}");
        let leaving = fade_out(OUT / 2);
        assert!((100..=155).contains(&leaving), "{leaving}");
    }
}
