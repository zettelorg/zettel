//! Which drawings and formulas are open at some point of the markup, before it is parsed.

#[derive(Debug, Clone, Copy)]
pub(super) enum Tag {
    Start,
    End,
}

/// A drawing or a formula, in which nothing is text whatever it looks like, not even a `<script>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Foreign {
    Math,
    Svg,
}

impl Foreign {
    fn named(name: &str) -> Option<Self> {
        if name.eq_ignore_ascii_case("math") {
            Some(Self::Math)
        } else if name.eq_ignore_ascii_case("svg") {
            Some(Self::Svg)
        } else {
            None
        }
    }
}

/// The drawings and formulas that are open, the outermost first. The end of one ends those in it, and nothing if there is none:
/// `</svg>` in a formula leaves it open.
#[derive(Debug, Default)]
pub(super) struct Around {
    open: Vec<Foreign>,
    drawings: usize,
}

impl Around {
    pub(super) fn is_html(&self) -> bool {
        self.open.is_empty()
    }

    /// Goes on behind a tag, of which `markup` is all.
    pub(super) fn go_past(&mut self, tag: Tag, name: &str, markup: &str) {
        let Some(foreign) = Foreign::named(name) else {
            return;
        };
        match tag {
            Tag::Start if ends_itself(markup) => {}
            Tag::Start => {
                self.open.push(foreign);
                self.drawings += usize::from(foreign == Foreign::Svg);
            }
            // Without this look, each of many ends would search all that are open.
            Tag::End if self.count(foreign) == 0 => {}
            Tag::End => {
                while let Some(ended) = self.open.pop() {
                    self.drawings -= usize::from(ended == Foreign::Svg);
                    if ended == foreign {
                        break;
                    }
                }
            }
        }
    }

    fn count(&self, foreign: Foreign) -> usize {
        match foreign {
            Foreign::Svg => self.drawings,
            Foreign::Math => self.open.len() - self.drawings,
        }
    }
}

/// Whether a tag is its own end, as `<svg/>`. In `<svg x=a/>` the stroke belongs to the value.
fn ends_itself(markup: &str) -> bool {
    let Some(before) = markup.strip_suffix("/>") else {
        return false;
    };
    let is_apart = |c: char| c.is_ascii_whitespace() || matches!(c, '"' | '\'' | '/');
    before.ends_with(is_apart) || !before.contains(|c: char| c.is_ascii_whitespace())
}
