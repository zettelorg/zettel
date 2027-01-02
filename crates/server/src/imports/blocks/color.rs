//! The nearest of our colours.

use zettel_api::BlockColor;
use zettel_import::Color;

/// How much colour there has to be for one to be seen, of 255.
const LEAST_CHROMA: u8 = 30;

/// `None` for black and white, which is how text looks that has no colour.
pub(in crate::imports) fn nearest(color: Color) -> Option<BlockColor> {
    let parts = [color.red, color.green, color.blue];
    let most = parts.into_iter().max().unwrap_or_default();
    let least = parts.into_iter().min().unwrap_or_default();
    if most - least < LEAST_CHROMA {
        return (70..=235).contains(&most).then_some(BlockColor::Grey);
    }
    Some(match hue(color, i32::from(most), i32::from(least)) {
        18..70 => BlockColor::Amber,
        70..190 => BlockColor::Green,
        190..250 => BlockColor::Blue,
        250..310 => BlockColor::Violet,
        _red_or_pink => BlockColor::Rose,
    })
}

/// In degrees: 0 is red, 120 green and 240 blue.
fn hue(color: Color, most: i32, least: i32) -> i32 {
    let [red, green, blue] = [color.red, color.green, color.blue].map(i32::from);
    let part = |from: i32, to: i32| (from - to) * 60 / (most - least);
    let hue = if most == red {
        part(green, blue)
    } else if most == green {
        120 + part(blue, red)
    } else {
        240 + part(red, green)
    };
    hue.rem_euclid(360)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_colour_has_a_nearest_one() {
        for (css, expected) in [
            // What the menu of Trilium's editor offers.
            ("hsl(0,75%,60%)", Some(BlockColor::Rose)),
            ("hsl(30,75%,60%)", Some(BlockColor::Amber)),
            ("hsl(60,75%,60%)", Some(BlockColor::Amber)),
            ("hsl(90,75%,60%)", Some(BlockColor::Green)),
            ("hsl(120,75%,60%)", Some(BlockColor::Green)),
            ("hsl(150,75%,60%)", Some(BlockColor::Green)),
            ("hsl(180,75%,60%)", Some(BlockColor::Green)),
            ("hsl(210,75%,60%)", Some(BlockColor::Blue)),
            ("hsl(240,75%,60%)", Some(BlockColor::Blue)),
            ("hsl(270,75%,60%)", Some(BlockColor::Violet)),
            ("hsl(0,0%,60%)", Some(BlockColor::Grey)),
            ("hsl(0,0%,90%)", Some(BlockColor::Grey)),
            ("#000000", None),
            ("#1a1a1a", None),
            ("white", None),
            // And others.
            ("#e64c4c", Some(BlockColor::Rose)),
            ("fuchsia", Some(BlockColor::Violet)),
            ("maroon", Some(BlockColor::Rose)),
            ("#ff69b4", Some(BlockColor::Rose)),
            ("navy", Some(BlockColor::Blue)),
            ("#ffff00", Some(BlockColor::Amber)),
        ] {
            let color = Color::from_css(css).unwrap();
            assert_eq!(nearest(color), expected, "{css}");
        }
    }
}
