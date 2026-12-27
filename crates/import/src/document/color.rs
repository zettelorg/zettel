//! CSS colours.

/// An opaque colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Color {
    /// Red.
    pub red: u8,
    /// Green.
    pub green: u8,
    /// Blue.
    pub blue: u8,
}

/// The colour names people type by hand. The editor itself writes `hsl()` and hex.
const NAMED: [(&str, [u8; 3]); 17] = [
    ("aqua", [0, 255, 255]),
    ("black", [0, 0, 0]),
    ("blue", [0, 0, 255]),
    ("fuchsia", [255, 0, 255]),
    ("gray", [128, 128, 128]),
    ("green", [0, 128, 0]),
    ("lime", [0, 255, 0]),
    ("maroon", [128, 0, 0]),
    ("navy", [0, 0, 128]),
    ("olive", [128, 128, 0]),
    ("orange", [255, 165, 0]),
    ("purple", [128, 0, 128]),
    ("red", [255, 0, 0]),
    ("silver", [192, 192, 192]),
    ("teal", [0, 128, 128]),
    ("white", [255, 255, 255]),
    ("yellow", [255, 255, 0]),
];

/// No colour takes this long to write, even with every digit a script might add.
const MAX_CSS_BYTES: usize = 128;

impl Color {
    const fn new([red, green, blue]: [u8; 3]) -> Self {
        Self { red, green, blue }
    }

    /// Reads a CSS colour: hex, `rgb()`, `hsl()` or a common name. Transparency is dropped.
    /// `None` for anything else, such as `var(…)` or `inherit`.
    #[must_use]
    pub fn from_css(css: &str) -> Option<Self> {
        if css.len() > MAX_CSS_BYTES {
            return None;
        }
        let css = css.trim().to_ascii_lowercase();
        if let Some(hex) = css.strip_prefix('#') {
            return from_hex(hex);
        }
        if let Some((function, arguments)) = css.split_once('(') {
            let arguments = numbers(arguments.strip_suffix(')')?)?;
            return match function {
                "rgb" | "rgba" => Some(from_rgb(arguments)),
                "hsl" | "hsla" => Some(from_hsl(arguments)),
                _ => None,
            };
        }
        NAMED
            .iter()
            .find(|(name, _)| *name == css)
            .map(|(_, rgb)| Self::new(*rgb))
    }
}

/// `rgb`, `rgba`, `rrggbb` or `rrggbbaa`.
fn from_hex(hex: &str) -> Option<Color> {
    let digits = hex
        .chars()
        .map(|digit| {
            digit
                .to_digit(16)
                .and_then(|value| u8::try_from(value).ok())
        })
        .collect::<Option<Vec<u8>>>()?;
    match digits.as_slice() {
        [red, green, blue] | [red, green, blue, _] => {
            Some(Color::new([red * 17, green * 17, blue * 17]))
        }
        [r1, r2, g1, g2, b1, b2] | [r1, r2, g1, g2, b1, b2, _, _] => {
            Some(Color::new([r1 * 16 + r2, g1 * 16 + g2, b1 * 16 + b2]))
        }
        _ => None,
    }
}

/// A number in a colour function, and whether it is a percentage.
#[derive(Clone, Copy)]
struct Argument {
    value: f64,
    is_percent: bool,
}

/// The first three arguments of a colour function, separated by commas, spaces or both.
fn numbers(arguments: &str) -> Option<[Argument; 3]> {
    let mut parsed = arguments
        .split([',', ' ', '/'])
        .filter(|part| !part.is_empty())
        .map(argument);
    Some([parsed.next()??, parsed.next()??, parsed.next()??])
}

fn argument(text: &str) -> Option<Argument> {
    let number = text.strip_suffix('%');
    let digits = number.unwrap_or_else(|| text.trim_end_matches("deg"));
    let value: f64 = digits.parse().ok()?;
    value.is_finite().then_some(Argument {
        value,
        is_percent: number.is_some(),
    })
}

fn from_rgb(arguments: [Argument; 3]) -> Color {
    Color::new(arguments.map(|argument| match argument.is_percent {
        true => channel(argument.value / 100.0),
        false => channel(argument.value / 255.0),
    }))
}

fn from_hsl([hue, saturation, lightness]: [Argument; 3]) -> Color {
    let saturation = (saturation.value / 100.0).clamp(0.0, 1.0);
    let lightness = (lightness.value / 100.0).clamp(0.0, 1.0);
    let chroma = saturation * lightness.min(1.0 - lightness);
    // The conversion given in the CSS Color specification.
    Color::new([0.0, 8.0, 4.0].map(|offset| {
        let position = (offset + hue.value.rem_euclid(360.0) / 30.0).rem_euclid(12.0);
        channel(lightness - chroma * (position - 3.0).min(9.0 - position).clamp(-1.0, 1.0))
    }))
}

/// A share of full intensity as a byte.
fn channel(share: f64) -> u8 {
    let intensity = share * 255.0;
    (0..=u8::MAX)
        .find(|byte| f64::from(*byte) + 0.5 > intensity)
        .unwrap_or(u8::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn css_colours() {
        let rgb = |css: &str| Color::from_css(css).map(|c| [c.red, c.green, c.blue]);
        assert_eq!(rgb("#f00"), Some([255, 0, 0]));
        assert_eq!(rgb("#1A2b3C"), Some([26, 43, 60]));
        assert_eq!(rgb("#1a2b3c80"), Some([26, 43, 60]));
        assert_eq!(rgb("rgb(1, 2, 3)"), Some([1, 2, 3]));
        assert_eq!(rgb("rgba(100% 0% 0% / 50%)"), Some([255, 0, 0]));
        assert_eq!(rgb("hsl(0, 75%, 60%)"), Some([230, 76, 76]));
        assert_eq!(rgb("hsl(120,100%,25%)"), Some([0, 128, 0]));
        assert_eq!(rgb("hsl(-120deg 100% 50%)"), Some([0, 0, 255]));
        assert_eq!(rgb(" Yellow "), Some([255, 255, 0]));
        for bad in [
            "",
            "#",
            "#12",
            "#ggg",
            "rgb(1,2)",
            "rgb(1,2,3",
            "var(--x)",
            "inherit",
        ] {
            assert_eq!(rgb(bad), None, "{bad}");
        }
    }
}
