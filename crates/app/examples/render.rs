//! Saves a picture of the break without opening a window:
//! `cargo run --example render -- picture.bmp 1600x900 fullscreen 1.0 "Title" "Text" [strict]`
//! The style is `fullscreen`, `popup`, or `blink` or `posture` for a small note.
use eyeprotect::break_screen::{blur, draw, text::Fonts};
use eyeprotect_core::engine::Nudge;
use std::{env, fs, time::Instant};

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let [file, size, style, open, title, text, rest @ ..] = &args[..] else {
        panic!("see the top of this file for how to use it");
    };
    let (w, h) = size.split_once('x').expect("a size such as 1600x900");
    let (w, h): (u32, u32) = (w.parse().unwrap(), h.parse().unwrap());
    // A stand-in desktop: a light window over a mid-blue background.
    let desk = |i: u32| {
        let (x, y) = (i % w * 100 / w, i / w * 100 / h);
        if (8..60).contains(&x) && (10..75).contains(&y) {
            0xFFFFFF
        } else {
            0x5080A0
        }
    };
    let desktop = blur::Image { width: w, height: h, pixels: (0..w * h).map(desk).collect() };
    let background = blur::blurred(&desktop);
    let note = match style.as_str() {
        "blink" => Some(Nudge::Blink),
        "posture" => Some(Nudge::Posture),
        _ => None,
    };
    let popup = note.is_some() || style == "popup";
    let fonts = Fonts::for_text(&format!("{title}{text}"));
    let view = draw::View {
        background: (!popup).then_some(&background),
        fonts: &fonts,
        title,
        text,
        popup,
        strict: !rest.is_empty(),
        snooze: true,
        note,
        seconds_left: 14,
        hold_progress: 0.4,
        eye_open: open.parse().unwrap(),
        gaze: (0.0, 0.0),
    };
    let mut pixels = vec![0; (w * h) as usize];
    for part in [draw::Part::All, draw::Part::Eye, draw::Part::Countdown] {
        let start = Instant::now();
        draw::draw(&mut pixels, w, h, &view, part);
        println!("{part:?}: {:.1} ms", start.elapsed().as_secs_f32() * 1000.0);
    }

    let mut bmp = b"BM".to_vec();
    let bytes = w * h * 4;
    for n in [54 + bytes, 0, 54, 40, w, h.wrapping_neg(), 1 | 32 << 16, 0, bytes, 0, 0, 0, 0] {
        bmp.extend(n.to_le_bytes());
    }
    bmp.extend(pixels.iter().flat_map(|p| p.to_le_bytes()));
    fs::write(file, bmp).unwrap();
}
