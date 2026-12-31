//! What a model thinks aloud before it answers. Many a model at home writes that into its answer, between
//! `<think>` and `</think>`, and the program that runs it leaves it there. It is nothing for a reader.

const OPEN: &str = "<think>";
const CLOSE: &str = "</think>";

/// Leaves out one such piece at the beginning of a text that comes in parts.
#[derive(Debug, Default)]
pub(super) struct Thoughts {
    at: At,
    /// What came and is not decided about.
    held: String,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum At {
    #[default]
    Beginning,
    Thinking,
    /// The thought is over, and nothing but white space has come since.
    Behind,
    Answer,
}

impl Thoughts {
    /// What of the text so far is for a reader and was not given out before.
    pub(super) fn take(&mut self, text: String) -> String {
        match self.at {
            At::Answer => return text,
            At::Behind => return self.begin(&text),
            At::Beginning | At::Thinking => {}
        }
        self.held += &text;
        if self.at == At::Beginning {
            let begun = self.held.trim_start();
            if begun.starts_with(OPEN) {
                self.at = At::Thinking;
            } else if OPEN.starts_with(begun) {
                return String::new();
            } else {
                return self.end();
            }
        }
        let Some(close) = self.held.find(CLOSE) else {
            return String::new();
        };
        self.at = At::Behind;
        let answer = self.held.split_off(close + CLOSE.len());
        self.held.clear();
        self.begin(&answer)
    }

    /// The answer begins with something that shows.
    fn begin(&mut self, text: &str) -> String {
        let text = text.trim_start();
        if !text.is_empty() {
            self.at = At::Answer;
        }
        text.to_owned()
    }

    /// What is left when nothing more comes. A thought that has no end is no answer either.
    pub(super) fn end(&mut self) -> String {
        let was = std::mem::replace(&mut self.at, At::Answer);
        let held = std::mem::take(&mut self.held);
        match was {
            At::Beginning => held,
            At::Thinking | At::Behind | At::Answer => String::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str, size: usize) -> String {
        let mut thoughts = Thoughts::default();
        let characters: Vec<char> = text.chars().collect();
        let parts = characters.chunks(size).map(|part| part.iter().collect());
        let mut shown: String = parts.map(|part| thoughts.take(part)).collect();
        shown += &thoughts.end();
        shown
    }

    #[test]
    fn what_a_model_thinks_aloud_is_left_out_however_it_is_cut() {
        for (text, shown) in [
            ("On the third.", "On the third."),
            ("<think>Rent?\n</think>\n\nOn the third.", "On the third."),
            ("\n<think></think>Yes", "Yes"),
            ("<b>is a tag</b>", "<b>is a tag</b>"),
            ("a < b", "a < b"),
            ("<thi", "<thi"),
            ("<think>without an end", ""),
            // Only at the beginning: later it is what the answer is about.
            (
                "The tag <think>x</think> hides it",
                "The tag <think>x</think> hides it",
            ),
        ] {
            for size in 1..=text.chars().count() {
                assert_eq!(read(text, size), shown, "{text:?} by {size}");
            }
        }
    }
}
