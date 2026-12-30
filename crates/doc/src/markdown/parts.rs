//! A long text in parts, for whoever cannot take all of it at once.

use zettel_api::MarkdownBody;

use super::Rendered;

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
}

/// `starts` are the places between blocks, in their order. `most` is at least 1, or there would be no end.
fn cut<'a>(text: &'a str, starts: &[usize], most: usize) -> Vec<&'a str> {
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
fn last_start(starts: &[usize], (begin, limit): (usize, usize)) -> Option<usize> {
    let (within, _) = starts.split_at(starts.partition_point(|start| *start <= limit));
    within.last().copied().filter(|start| *start > begin)
}

/// The place right behind the last of these characters, each of which is one byte.
fn after_last(text: &str, end: char) -> Option<usize> {
    text.rfind(end).map(|at| at + end.len_utf8())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::markdown::{Names, parse, render};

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
