//! What is open around the next block of a text, which can be nested as deep as a page has blocks.

/// One of them.
#[derive(Debug, Clone, Copy)]
pub(super) enum Container {
    /// A block whose children come next.
    Host { is_toggle: bool },
    /// A list and the number of its next item, if it has numbers.
    List { next: Option<u32> },
}

/// **Whatever is asked of them as a whole is counted as they open and close.** Nobody can go through them: a text has millions
/// of lines, and one that asked each container for each line would take minutes.
#[derive(Debug, Default)]
pub(super) struct Containers {
    open: Vec<Container>,
    toggles: usize,
    lists: usize,
}

#[cfg(test)]
thread_local! {
    /// How often one was looked at.
    static LOOKS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Notes for the tests that one container is looked at. Everything that does so calls it.
fn look() {
    #[cfg(test)]
    LOOKS.with(|looks| looks.set(looks.get() + 1));
}

impl Containers {
    pub(super) fn push(&mut self, container: Container) {
        look();
        self.open.push(container);
        if let Some(count) = self.count_of(container) {
            *count += 1;
        }
    }

    pub(super) fn pop(&mut self) -> Option<Container> {
        look();
        let container = self.open.pop()?;
        if let Some(count) = self.count_of(container) {
            *count -= 1;
        }
        Some(container)
    }

    fn count_of(&mut self, container: Container) -> Option<&mut usize> {
        match container {
            Container::Host { is_toggle: true } => Some(&mut self.toggles),
            Container::List { .. } => Some(&mut self.lists),
            // The rest.
            Container::Host { is_toggle: false } => None,
        }
    }

    /// The number that the next item of the innermost list gets, if that has numbers. The one after it gets the next.
    pub(super) fn number(&mut self) -> Option<u32> {
        look();
        let Some(Container::List { next: Some(next) }) = self.open.last_mut() else {
            return None;
        };
        let number = *next;
        *next = number.saturating_add(1);
        Some(number)
    }

    pub(super) fn ends_with_toggle(&self) -> bool {
        look();
        matches!(self.open.last(), Some(Container::Host { is_toggle: true }))
    }

    /// Whether the lines of a paragraph have nothing before them: a toggle is written around its lines, and everything else has
    /// its signs in each of them.
    pub(super) fn are_toggles(&self) -> bool {
        self.toggles == self.open.len()
    }

    /// How many quotes there are, which have a sign of their own in a line.
    pub(super) fn quotes(&self) -> usize {
        // Each item of a list is a host as well.
        (self.open.len()).saturating_sub(self.toggles + 2 * self.lists)
    }
}

#[cfg(test)]
mod tests {
    use super::LOOKS;
    use crate::markdown::{Names, parse};

    /// How often a container is looked at while this is read, and what the last block says.
    fn looks(markdown: &str) -> (usize, String) {
        LOOKS.set(0);
        let read = parse(markdown, &Names::default()).unwrap();
        let last = serde_json::to_string(&read.blocks.last()).unwrap();
        (LOOKS.get(), last)
    }

    const DEEP: usize = 300;

    #[test]
    fn the_lines_of_a_formula_look_at_nothing_that_is_around_them() {
        for (sign, further) in [("> ", "> "), ("- ", "  "), ("- > ", "  > ")] {
            let (first, before) = (sign.repeat(DEEP), further.repeat(DEEP));
            let formula = |lines: usize| {
                let lines = "a\n".repeat(lines);
                looks(&format!(
                    "{first}x\n{before}\n{before}$$\n{lines}{before}$$\n"
                ))
            };
            let ((few, _), (many, last)) = (formula(1), formula(5_000));
            assert!(last.contains("math"), "{sign:?} {last}");
            assert_eq!(few, many, "{sign:?}");
            // Each opens and closes, with the list that it may be in.
            assert!(few <= 8 * DEEP, "{sign:?} {few}");
        }
    }

    #[test]
    fn neither_does_one_formula_after_the_other() {
        let before = "> ".repeat(DEEP);
        let of = |formulas: usize| {
            let formulas = format!("{before}\n{before}$$a$$\n").repeat(formulas);
            looks(&format!("{before}x\n{formulas}"))
        };
        let ((few, _), (many, last)) = (of(1), of(500));
        assert!(last.contains("math"), "{last}");
        assert_eq!(few, many);
    }
}
