//! The `srcset` of an image: several addresses, each with how large its picture is.
//!
//! It is taken apart as the HTML standard says, in one pass. An address can have commas in it, so it ends at white space
//! and not at the first comma.

/// How large a picture says it is. Widths are compared with widths, and a density says less than any of them.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Size {
    width: u64,
    density: f64,
}

impl Size {
    /// Of one that says something else. A browser leaves it out, but nobody comes back for it after an import.
    const UNKNOWN: Self = Self {
        width: 0,
        density: 0.0,
    };

    fn read(descriptors: &str) -> Self {
        let mut size = Self {
            width: 0,
            density: 1.0,
        };
        for descriptor in descriptors.split_ascii_whitespace() {
            let number = descriptor.get(..descriptor.len().saturating_sub(1));
            let number = number.unwrap_or_default();
            let read = match descriptor.as_bytes().last() {
                Some(b'w') => number.parse().ok().map(|width| size.width = width),
                Some(b'x') => density(number).map(|density| size.density = density),
                // The height, which the standard reserves.
                Some(b'h') => number.parse().ok().map(|_height: u64| ()),
                _ => None,
            };
            if read.is_none() {
                return Self::UNKNOWN;
            }
        }
        size
    }

    fn is_over(self, other: Self) -> bool {
        let densities = self.density.total_cmp(&other.density);
        self.width.cmp(&other.width).then(densities).is_gt()
    }
}

fn density(number: &str) -> Option<f64> {
    let density: f64 = number.parse().ok()?;
    (density.is_finite() && density >= 0.0).then_some(density)
}

/// The address of the largest picture, and the first of those that are equal.
pub(super) fn largest(srcset: &str) -> Option<&str> {
    let mut largest: Option<(&str, Size)> = None;
    let mut rest = srcset;
    while let Some((address, descriptors, after)) = next(rest) {
        rest = after;
        let size = Size::read(descriptors);
        if largest.is_none_or(|(_, before)| size.is_over(before)) {
            largest = Some((address, size));
        }
    }
    largest.map(|(address, _)| address)
}

/// The next address, what is said about it, and everything after that.
fn next(srcset: &str) -> Option<(&str, &str, &str)> {
    let start = srcset.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == ',');
    if start.is_empty() {
        return None;
    }
    let end = start.find(|c: char| c.is_ascii_whitespace());
    let (address, rest) = start.split_at(end.unwrap_or(start.len()));
    let whole = address.trim_end_matches(',');
    if whole.len() < address.len() {
        return Some((whole, "", rest));
    }
    let (descriptors, after) = rest.split_at(descriptors_end(rest));
    Some((address, descriptors, after))
}

/// A comma in brackets belongs to what is said about the picture.
fn descriptors_end(rest: &str) -> usize {
    let mut is_in_brackets = false;
    let end = rest.bytes().position(|byte| {
        match byte {
            b'(' => is_in_brackets = true,
            b')' => is_in_brackets = false,
            _ => {}
        }
        byte == b',' && !is_in_brackets
    });
    end.unwrap_or(rest.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_largest_picture_wins() {
        for (srcset, address) in [
            ("s.png 276w, l.png 700w, m.png 500w", Some("l.png")),
            ("one.png, two.png 2x, half.png .5x", Some("two.png")),
            ("a.png 1.5x,b.png 1.5x", Some("a.png")),
            ("only.png", Some("only.png")),
            ("a.png 100w 50h, b.png 2x", Some("a.png")),
            // Commas in an address, and right behind one.
            (
                "https://a.example/w_100,h_50/a.png 100w, https://a.example/w_900,h_50/a.png 900w",
                Some("https://a.example/w_900,h_50/a.png"),
            ),
            ("data:image/png;base64,AA== 1x, b.png 2x", Some("b.png")),
            ("a.png,b.png 2x", Some("a.png,b.png")),
            ("a.png, b.png,, c.png 3x", Some("c.png")),
        ] {
            assert_eq!(largest(srcset), address, "{srcset}");
        }
    }

    #[test]
    fn a_malformed_one_still_has_its_addresses() {
        for (srcset, address) in [
            ("", None),
            (" , ,\n", None),
            ("a.png 300", Some("a.png")),
            ("a.png big, b.png 1w", Some("b.png")),
            ("a.png -5w, b.png 1x", Some("b.png")),
            ("a.png infx, b.png NaNx, c.png 1x", Some("c.png")),
            ("a.png 99999999999999999999999w, b.png 1w", Some("b.png")),
            ("a.png calc(1x, 2x), b.png 1x", Some("b.png")),
            ("a.png (2x, b.png 2x", Some("a.png")),
            ("é.png w, ü.png 1é", Some("é.png")),
        ] {
            assert_eq!(largest(srcset), address, "{srcset}");
        }
    }
}
