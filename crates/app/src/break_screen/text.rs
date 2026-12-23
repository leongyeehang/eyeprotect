//! Fonts, and fitting the user's own words into the space there is.
use ab_glyph::{Font, FontRef, FontVec, GlyphId, OutlinedGlyph, Point};

const REGULAR: &[u8] = include_bytes!("../../assets/AtkinsonHyperlegibleNext-Regular.ttf");
const SEMIBOLD: &[u8] = include_bytes!("../../assets/AtkinsonHyperlegibleNext-SemiBold.ttf");
pub const LINE_HEIGHT: f32 = 1.2;
/// Fonts that come with Windows, tried in this order.
const SYSTEM_FONTS: [&str; 7] = [
    "segoeui.ttf",
    "msyh.ttc",
    "YuGothM.ttc",
    "malgun.ttf",
    "Nirmala.ttc",
    "seguisym.ttf",
    "seguiemj.ttf",
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Weight {
    Regular,
    SemiBold,
}

pub struct Fonts {
    regular: FontRef<'static>,
    semibold: FontRef<'static>,
    /// Loaded only when the words need them, because some take 20 MB.
    system: Vec<FontVec>,
}

impl Fonts {
    /// Fonts that can show every character in `text`, as far as this computer has them.
    pub fn for_text(text: &str) -> Fonts {
        // The fonts are compiled in, so a failure here would be a broken build.
        let embedded = |data| FontRef::try_from_slice(data).expect("embedded font is valid");
        let mut fonts =
            Fonts { regular: embedded(REGULAR), semibold: embedded(SEMIBOLD), system: vec![] };
        let mut names = SYSTEM_FONTS.to_vec();
        // Chinese and Japanese share characters but draw some of them differently.
        if text.chars().any(|c| ('\u{3040}'..='\u{30FF}').contains(&c)) {
            names.swap(1, 2);
        }
        for name in names {
            if text.chars().all(|c| is_invisible(c) || fonts.has(c)) {
                break;
            }
            let Some(font) = system_font(name) else { continue };
            if text.chars().any(|c| !is_invisible(c) && !fonts.has(c) && font.glyph_id(c).0 != 0) {
                fonts.system.push(font);
            }
        }
        fonts
    }

    pub fn has(&self, c: char) -> bool {
        self.regular.glyph_id(c).0 != 0 || self.system.iter().any(|f| f.glyph_id(c).0 != 0)
    }

    /// The width of `text` in pixels, at `size` pixels per em.
    pub fn width(&self, text: &str, weight: Weight, size: f32) -> f32 {
        text.chars().map(|c| self.advance(c, weight)).sum::<f32>() * size
    }

    /// Calls `draw` for each character's shape, starting at `x`.
    pub fn outline(
        &self,
        text: &str,
        weight: Weight,
        size: f32,
        (mut x, baseline): (f32, f32),
        mut draw: impl FnMut(OutlinedGlyph),
    ) {
        for c in text.chars() {
            let position = Point { x, y: baseline };
            let glyph = match self.find(c, weight) {
                Some((Found::Embedded(f), id)) => outlined(f, id, size, position),
                Some((Found::System(f), id)) => outlined(f, id, size, position),
                None => None,
            };
            if let Some(glyph) = glyph {
                draw(glyph);
            }
            x += self.advance(c, weight) * size;
        }
    }

    fn find(&self, c: char, weight: Weight) -> Option<(Found<'_>, GlyphId)> {
        if is_invisible(c) {
            return None;
        }
        let own = if weight == Weight::Regular { &self.regular } else { &self.semibold };
        let embedded = Some((Found::Embedded(own), own.glyph_id(c)));
        let system = self.system.iter().map(|f| (Found::System(f), f.glyph_id(c)));
        embedded.into_iter().chain(system).find(|(_, id)| id.0 != 0)
    }

    /// Per em. Characters that no font has take no space.
    fn advance(&self, c: char, weight: Weight) -> f32 {
        match self.find(c, weight) {
            Some((Found::Embedded(f), id)) => f.h_advance_unscaled(id) / em(f),
            Some((Found::System(f), id)) => f.h_advance_unscaled(id) / em(f),
            None => 0.0,
        }
    }

    /// Splits `text` into lines, at the largest size up to `size` that fits the space.
    pub fn fit(&self, text: &str, weight: Weight, size: f32, width: f32, height: f32) -> Fitted {
        let mut size = size;
        loop {
            let lines = self.wrap(text, weight, size, width);
            // The size limit only matters for windows too small to read anyway.
            if lines.len() as f32 * size * LINE_HEIGHT <= height || size < 1.0 {
                return Fitted { lines, size };
            }
            size *= 0.95;
        }
    }

    fn wrap(&self, text: &str, weight: Weight, size: f32, max: f32) -> Vec<String> {
        let fits = |t: &str| self.width(t.trim_end(), weight, size) <= max;
        let mut lines = vec![];
        let mut line = String::new();
        for piece in pieces(text.trim()) {
            if !line.is_empty() && !fits(&format!("{line}{piece}")) {
                lines.push(std::mem::take(&mut line));
            }
            if fits(piece) {
                line += piece;
                continue;
            }
            // One very long word: break it wherever the line is full.
            for c in piece.chars() {
                if !line.is_empty() && !fits(&format!("{line}{c}")) {
                    lines.push(std::mem::take(&mut line));
                }
                line.push(c);
            }
        }
        lines.push(line);
        lines.retain_mut(|l| {
            l.truncate(l.trim_end().len());
            !l.is_empty()
        });
        lines
    }
}

pub struct Fitted {
    pub lines: Vec<String>,
    pub size: f32,
}

impl Fitted {
    pub fn height(&self) -> f32 {
        self.lines.len() as f32 * self.size * LINE_HEIGHT
    }
}

enum Found<'a> {
    Embedded(&'a FontRef<'static>),
    System(&'a FontVec),
}

fn em(font: &impl Font) -> f32 {
    font.units_per_em().unwrap_or(1000.0)
}

fn outlined(font: &impl Font, id: GlyphId, size: f32, at: Point) -> Option<OutlinedGlyph> {
    // The library measures sizes from the top to the bottom of the font, not per em.
    let scale = size * font.height_unscaled() / em(font);
    font.outline_glyph(id.with_scale_and_position(scale, at))
}

/// Joiners and style marks inside emoji, which have no picture of their own.
fn is_invisible(c: char) -> bool {
    matches!(c, '\u{200B}'..='\u{200F}' | '\u{2060}' | '\u{FE00}'..='\u{FE0F}' | '\u{FEFF}')
}

/// Text cut wherever a line may end: after spaces, and around Chinese and Japanese characters.
fn pieces(text: &str) -> impl Iterator<Item = &str> {
    let is_wide = |c: char| matches!(c, '\u{2E80}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}');
    let no_start = |c: char| "、。，．！？：；）」』】》ー".contains(c);
    let mut start = 0;
    let mut cuts: Vec<_> = text
        .char_indices()
        .zip(text.chars().skip(1))
        .filter(|((_, a), b)| (*a == ' ' || is_wide(*a) || is_wide(*b)) && !no_start(*b))
        .map(|((at, a), _)| at + a.len_utf8())
        .collect();
    cuts.push(text.len());
    cuts.into_iter().map(move |end| &text[std::mem::replace(&mut start, end)..end])
}

#[cfg(windows)]
fn system_font(name: &str) -> Option<FontVec> {
    let windows = std::env::var_os("SystemRoot")?;
    let data = std::fs::read(std::path::Path::new(&windows).join("Fonts").join(name)).ok()?;
    FontVec::try_from_vec_and_index(data, 0).ok()
}

#[cfg(not(windows))]
fn system_font(_: &str) -> Option<FontVec> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use Weight::*;

    const DEFAULT: &str = "Look at something 20 feet (6\u{a0}m) away";

    fn fit(text: &str, width: f32, height: f32) -> Fitted {
        Fonts::for_text(text).fit(text, SemiBold, 60.0, width, height)
    }

    #[test]
    fn short_text_keeps_its_size() {
        let f = fit(DEFAULT, 1280.0, 150.0);
        assert_eq!((f.lines.as_slice(), f.size), (&[DEFAULT.to_string()][..], 60.0));
    }

    #[test]
    fn wraps_at_spaces_but_not_inside_six_metres() {
        for width in (320..1200).step_by(10) {
            let f = fit(DEFAULT, width as f32, 9999.0);
            assert_eq!(f.lines.join(" "), DEFAULT);
        }
    }

    #[test]
    fn everything_fits_and_nothing_is_lost() {
        let texts = [
            "word ".repeat(24),
            "x".repeat(120),
            "W".repeat(120),
            "看".repeat(120),
            "a very unremarkable sentence, incomprehensibilities included".into(),
        ];
        for text in texts {
            let fonts = Fonts::for_text(&text);
            for (width, height) in [(1280.0, 150.0), (290.0, 48.0), (60.0, 20.0)] {
                let f = fonts.fit(&text, SemiBold, 60.0, width, height);
                assert!(f.height() <= height, "{} in {width}x{height}", &text[..5]);
                for line in &f.lines {
                    assert!(fonts.width(line, SemiBold, f.size) <= width + 0.1);
                }
                let squeeze = |t: &str| t.replace(' ', "");
                assert_eq!(squeeze(&f.lines.concat()), squeeze(&text));
            }
        }
    }

    #[test]
    fn chinese_wraps_without_spaces_or_leading_punctuation() {
        let text = "看看远处，慢慢眨眼。让眼睛休息一下吧。";
        for width in (130..900).step_by(7) {
            let f = fit(text, width as f32, 9999.0);
            assert_eq!(f.lines.concat(), text);
            assert!(!f.lines.iter().any(|l| l.starts_with(['，', '。'])), "{:?}", f.lines);
        }
    }

    #[test]
    fn empty_text_has_no_lines() {
        for text in ["", "   "] {
            let f = fit(text, 100.0, 100.0);
            assert!(f.lines.is_empty() && f.height() == 0.0);
        }
    }

    #[test]
    fn plain_words_need_no_system_fonts() {
        assert!(Fonts::for_text(DEFAULT).system.is_empty());
        assert!(Fonts::for_text("Ça va? Größe, señor \u{2019}").system.is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn other_scripts_use_windows_fonts() {
        for text in ["看看远处", "遠くを見て", "Посмотри вдаль", "👁\u{fe0f}"]
        {
            let fonts = Fonts::for_text(text);
            assert!(text.chars().all(|c| is_invisible(c) || fonts.has(c)), "{text}");
            assert!(!fonts.system.is_empty() && fonts.width(text, Regular, 10.0) > 0.0);
        }
    }

    #[test]
    fn unknown_characters_are_skipped() {
        let fonts = Fonts::for_text("a\u{E123}b");
        let drawn = |t: &str| {
            let mut n = 0;
            fonts.outline(t, Regular, 20.0, (0.0, 0.0), |_| n += 1);
            n
        };
        assert_eq!(drawn("ab"), 2);
        assert!(drawn("a\u{E123}b") >= 2);
    }
}
