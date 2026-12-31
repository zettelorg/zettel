//! A long text in parts, for whoever cannot take all of it at once, or only what stands under one heading of it.

use zettel_api::MarkdownBody;

use super::Rendered;
use super::render::Start;
use crate::words::Stretch;

impl Rendered {
    /// The Markdown in parts of at most [`MarkdownBody::PART_CHARS`] characters. Together they are all of it, to the
    /// letter, and there is always one.
    ///
    /// A part ends between two blocks. Only a block that is longer than a whole part is cut: between two lines, and a line
    /// that is too long by itself after a space, if it has one.
    #[must_use]
    pub fn parts(&self) -> Vec<&str> {
        cut(&self.markdown, &self.starts, MarkdownBody::PART_CHARS)
    }

    /// Only the text of some of its blocks, to the letter as it is in all of it: so a piece of it can be exchanged there.
    /// `blocks` are among those that this was made of. What is lost, and the names, are still those of all of it.
    #[must_use]
    pub fn only(self, blocks: &Stretch) -> Self {
        let is_in = |start: &&Start| blocks.has(start.block);
        let starts: Vec<Start> = self
            .starts
            .iter()
            .skip_while(|it| !is_in(it))
            .copied()
            .collect();
        let begin = starts.first().map_or(self.markdown.len(), |start| start.at);
        let next = starts.iter().find(|start| !is_in(start));
        let end = next.map_or(self.markdown.trim_end_matches('\n').len(), |start| {
            start.before
        });
        let text = self.markdown.get(begin..end).unwrap_or_default();
        let markdown = if text.is_empty() {
            String::new()
        } else {
            format!("{text}\n")
        };
        let starts = starts.into_iter().take_while(|start| start.at < end);
        let starts = starts.map(|start| Start {
            at: start.at - begin,
            before: start.before.saturating_sub(begin),
            ..start
        });
        Self {
            starts: starts.collect(),
            markdown,
            ..self
        }
    }
}

/// `starts` are the places between blocks, in their order. `most` is at least 1, or there would be no end.
fn cut<'a>(text: &'a str, starts: &[Start], most: usize) -> Vec<&'a str> {
    let mut parts = Vec::new();
    let (mut rest, mut begin) = (text, 0);
    while let Some((limit, _)) = rest.char_indices().nth(most) {
        let (window, _) = rest.split_at(limit);
        let end = last_start(starts, (begin, begin + limit))
            .map(|start| start - begin)
            .or_else(|| after_last(window, '\n'))
            .or_else(|| after_last(window, ' '))
            .unwrap_or(limit);
        let (part, after) = rest.split_at(end);
        parts.push(part);
        (rest, begin) = (after, begin + end);
    }
    parts.push(rest);
    parts
}

/// The last start of a block after `begin`, up to `limit`.
fn last_start(starts: &[Start], (begin, limit): (usize, usize)) -> Option<usize> {
    let (within, _) = starts.split_at(starts.partition_point(|start| start.at <= limit));
    within
        .last()
        .map(|start| start.at)
        .filter(|start| *start > begin)
}

/// The place right behind the last of these characters, each of which is one byte.
fn after_last(text: &str, end: char) -> Option<usize> {
    text.rfind(end).map(|at| at + end.len_utf8())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::markdown::{Names, parse, render};
    use crate::words::under;

    const PAGE: &str = "\
# Soup

- peas
  - green ones
- <u>lëeks</u>

```rust
let a = 1;

let b = 2;
```

| a | b |
| --- | --- |
| c | d |

<details><summary>More</summary>

> Quöte with some words

</details>
";

    fn rendered(markdown: &str) -> Rendered {
        let names = Names::default();
        let blocks = parse(markdown, &names).unwrap().blocks;
        let rendered = render(&blocks, &names).unwrap();
        assert_eq!(rendered.markdown, markdown);
        rendered
    }

    fn cut_at(markdown: &str, most: usize) -> Vec<String> {
        let Rendered {
            markdown, starts, ..
        } = rendered(markdown);
        let parts = cut(&markdown, &starts, most);
        parts.into_iter().map(str::to_owned).collect()
    }

    #[test]
    fn all_parts_together_are_the_text_and_none_is_too_long() {
        for most in 1..=PAGE.len() {
            let parts = cut_at(PAGE, most);
            assert_eq!(parts.concat(), PAGE, "{most}");
            let sizes = parts.iter().map(|part| part.chars().count());
            assert!(sizes.clone().all(|size| (1..=most).contains(&size)));
            let all = PAGE.chars().count();
            assert!(parts.len() >= all.div_ceil(most), "{most}");
        }
        assert_eq!(cut_at(PAGE, PAGE.chars().count()), [PAGE]);
    }

    #[test]
    fn a_part_ends_between_blocks() {
        let parts = cut_at(PAGE, 50);
        let expected = [
            "# Soup\n\n- peas\n  - green ones\n- <u>lëeks</u>\n\n",
            "```rust\nlet a = 1;\n\nlet b = 2;\n```\n\n",
            "| a | b |\n| --- | --- |\n| c | d |\n\n",
            "<details><summary>More</summary>\n\n",
            "> Quöte with some words\n\n</details>\n",
        ];
        assert_eq!(parts, expected);
    }

    /// No other place is left there.
    #[test]
    fn a_block_that_is_longer_than_a_part_is_cut_between_lines_and_then_after_a_space() {
        let code = "```\none\ntwo three\nabcdefghijklmno\n```\n";
        let expected = ["```\none\n", "two three\n", "abcdefghijkl", "mno\n```\n"];
        assert_eq!(cut_at(code, 12), expected);
        let line = "one two three fourfivesix\n";
        let expected = ["one two ", "three ", "fourfivesi", "x\n"];
        assert_eq!(cut_at(line, 10), expected);
    }

    fn under_heading(markdown: &str, heading: &str) -> Rendered {
        let names = Names::default();
        let blocks = parse(markdown, &names).unwrap().blocks;
        let stretch = under(&blocks, &names, heading).unwrap();
        let whole = render(&blocks, &names).unwrap();
        let (lost, prints) = (whole.lost.clone(), whole.names);
        let only = whole.only(&stretch);
        assert_eq!((&only.lost, &only.names), (&lost, &prints));
        assert_eq!(only.parts().concat(), only.markdown);
        only
    }

    /// Whoever exchanges a piece of what they have read does it on the page, so it has to be there just like this.
    #[test]
    fn what_stands_under_a_heading_is_a_piece_of_the_whole_to_the_letter() {
        let page = "\
# Trip

1. one

## Food

- a

<details><summary>More</summary>

### Inside

b

</details>

## Way

> <br>
>
> ### Quoted
>
> c
>
> ### Next
>
> d

e

# Costs
";
        for (heading, expected) in [
            (
                "Food",
                "## Food\n\n- a\n\n<details><summary>More</summary>\n\n### Inside\n\nb\n\n</details>\n",
            ),
            ("Inside", "### Inside\n\nb\n"),
            ("Costs", "# Costs\n"),
        ] {
            let only = under_heading(page, heading).markdown;
            assert_eq!(only, expected);
            assert!(page.contains(&only), "{only}");
        }
        for heading in ["Trip", "Food", "Inside", "Way", "Quoted", "Next", "Costs"] {
            let only = under_heading(page, heading).markdown;
            assert!(page.contains(&only), "{only}");
            assert!(only.lines().next().unwrap().ends_with(heading), "{only}");
        }
        let trip = under_heading(page, "Trip").markdown;
        assert_eq!(format!("{trip}\n# Costs\n"), page);
    }

    #[test]
    fn a_long_section_has_parts_like_a_page() {
        let line = "ä".repeat(99);
        let long = [line.as_str(); 500].join("\n\n");
        let page = format!("# A\n\na\n\n# B\n\n{long}\n\n# C\n\nc\n");
        let only = under_heading(&page, "B");
        assert_eq!(only.markdown, format!("# B\n\n{long}\n"));
        let parts = only.parts();
        assert_eq!(parts.len(), 2);
        assert!(parts[0].ends_with("ä\n\n"));
    }

    #[test]
    fn a_page_without_text_has_one_part() {
        assert_eq!(cut_at("", 5), [""]);
        assert_eq!(rendered("").parts(), [""]);
    }

    #[test]
    fn a_part_has_as_much_as_is_said() {
        let line = "ä".repeat(99);
        let page = [line.as_str(); 1000].join("\n\n") + "\n";
        let page = rendered(&page);
        let sizes: Vec<_> = page
            .parts()
            .iter()
            .map(|part| part.chars().count())
            .collect();
        // A line and what is behind it have 101 characters, and 396 of them fit.
        assert_eq!(sizes, [396 * 101, 396 * 101, 208 * 101 - 1]);
    }
}
