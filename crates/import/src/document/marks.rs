//! Inline formatting.

use super::Color;

/// One kind of inline formatting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Mark {
    /// Bold.
    Bold,
    /// Italic.
    Italic,
    /// Underlined.
    Underline,
    /// Struck through.
    Strike,
    /// Monospaced.
    Code,
    /// A formula in the notation of LaTeX, with the signs around it that the program writes.
    Math,
    /// Text colour.
    Color(Color),
    /// Background colour.
    Background(Color),
}

/// The formatting of a piece of text. It holds at most one text and one background colour.
///
/// Every piece of text carries one, so it is small and lives without an allocation.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Marks {
    /// One bit for each mark in [`PLAIN`], in that order.
    plain: u8,
    color: Option<Color>,
    background: Option<Color>,
}

/// The marks without a colour, in the order [`Marks::iter`] gives them.
const PLAIN: [Mark; 6] = [
    Mark::Bold,
    Mark::Italic,
    Mark::Underline,
    Mark::Strike,
    Mark::Code,
    Mark::Math,
];

impl Marks {
    /// Adds a mark. A colour replaces the one before it.
    pub fn add(&mut self, mark: Mark) {
        match mark {
            Mark::Color(color) => self.color = Some(color),
            Mark::Background(color) => self.background = Some(color),
            Mark::Bold
            | Mark::Italic
            | Mark::Underline
            | Mark::Strike
            | Mark::Code
            | Mark::Math => {
                self.plain |= bit(mark);
            }
        }
    }

    /// Whether the text has this mark.
    #[must_use]
    pub fn contains(&self, mark: Mark) -> bool {
        match mark {
            Mark::Color(color) => self.color == Some(color),
            Mark::Background(color) => self.background == Some(color),
            Mark::Bold
            | Mark::Italic
            | Mark::Underline
            | Mark::Strike
            | Mark::Code
            | Mark::Math => self.plain & bit(mark) != 0,
        }
    }

    /// The marks, in a fixed order.
    pub fn iter(&self) -> impl Iterator<Item = Mark> {
        let plain = self.plain;
        PLAIN
            .into_iter()
            .filter(move |mark| plain & bit(*mark) != 0)
            .chain(self.color.map(Mark::Color))
            .chain(self.background.map(Mark::Background))
    }

    /// Whether the text is unformatted.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// The bit of a mark without a colour; zero for the others.
fn bit(mark: Mark) -> u8 {
    (0..)
        .zip(PLAIN)
        .find(|(_, plain)| *plain == mark)
        .map_or(0, |(position, _)| 1 << position)
}

impl FromIterator<Mark> for Marks {
    fn from_iter<I: IntoIterator<Item = Mark>>(marks: I) -> Self {
        let mut all = Self::default();
        for mark in marks {
            all.add(mark);
        }
        all
    }
}
