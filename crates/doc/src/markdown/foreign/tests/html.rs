//! Blocks of HTML: each address and each end of a toggle is on the page, has its effect, or is counted.

use super::*;

#[test]
fn a_picture_before_the_end_of_a_toggle_ends_nothing_else() {
    is(
        "<details>\n<summary>S</summary>\n\n<img src=\"map.png\">\n</details>\n\nafter",
        Dialect::Markdown,
        "toggle: S\n  image Some(2) \"\" None:\nparagraph: after",
        &[],
    );
    // All of it without an empty line.
    is(
        "<details>\n<summary>S</summary>\n<p><img src=map.png></p>\n</details>\nafter",
        Dialect::Markdown,
        "toggle: S\n  image Some(2) \"\" None:\nparagraph: after",
        &[],
    );
}

#[test]
fn what_stands_beside_a_picture_is_not_forgotten() {
    use Changed as C;
    for beside in [
        "<iframe src=\"https://example.org/v\"></iframe>",
        "<video src=\"https://example.org/v\"></video>",
        "<source srcset=\"https://example.org/v\">",
        "<a href=\"https://example.org/v\"></a>",
    ] {
        let (page, changed) = read(
            &format!("<p><img src=map.png>{beside}</p>"),
            Dialect::Markdown,
        );
        assert!(page.contains("https://example.org/v"), "{page}");
        assert_eq!(changed, [(C::HtmlAsText, 1)], "{beside}");
    }
    // The same picture for other screens, as many READMEs have it.
    is(
        "<picture>\n<source media=\"(prefers-color-scheme: dark)\" srcset=\"dark.png\">\n<img src=\"map.png\" srcset=\"big.png 2x\">\n</picture>",
        Dialect::Markdown,
        "image Some(2) \"\" None:",
        &[(C::PictureVersion, 2)],
    );
}

/// A line of a block, with an `@` for its address, and whether that may be only counted.
const LINES: [(&str, bool); 16] = [
    ("<img src=\"@\">", false),
    ("<img src='@' alt=m width=20/>", false),
    ("<p align=center><img src=@ ></p>", false),
    ("<a href=\"@\"><img src=map.png></a>", false),
    (
        "<a href=\"@\"><img src=map.png alt=m><img src=map.png></a>",
        false,
    ),
    ("<a href=\"@\"></a>", false),
    ("<a href=\"@\">", false),
    ("</a>", false),
    ("<img src=map.png srcset=\"@\">", true),
    (
        "<picture><source srcset=\"@\"><img src=map.png></picture>",
        true,
    ),
    ("<video src=\"@\"></video>", false),
    ("<iframe src=\"@\"></iframe>", false),
    ("<source src=\"@\">", false),
    ("words @ here", false),
    ("<details>\n<summary>S</summary>", false),
    ("</details>", false),
];

proptest::proptest! {
    #[test]
    fn nothing_of_a_block_goes_without_a_word(
        lines in proptest::collection::vec(proptest::sample::select(LINES.to_vec()), 1..8),
    ) {
        let address = |at: usize| format!("https://example.org/{}end", char::from(b'a' + u8::try_from(at).unwrap()));
        let html: Vec<_> = lines.iter().enumerate().map(|(at, (line, _))| line.replace('@', &address(at))).collect();
        let html = format!("<div>\n{}\n</div>\n\nbehind", html.join("\n"));
        let (page, changed) = read(&html, Dialect::Markdown);
        let counted = |what: Changed| changed.iter().find(|(it, _)| *it == what).map_or(0, |(_, times)| *times);
        let mut versions = 0;
        for (at, (line, is_version)) in lines.iter().enumerate() {
            let is_there = !line.contains('@') || page.contains(&address(at));
            versions += usize::from(*is_version && !is_there);
            proptest::prop_assert!(is_there || *is_version, "{} is lost:\n{html}\n\n{page}", address(at));
        }
        proptest::prop_assert_eq!(versions, counted(Changed::PictureVersion), "{}\n\n{}", html, page);
        // Each end of a toggle ends one, or stands there.
        let (mut open, mut left) = (0_usize, 0);
        for (line, _) in &lines {
            match *line {
                "</details>" if open == 0 => left += 1,
                "</details>" => open -= 1,
                line => open += usize::from(line.starts_with("<details>")),
            }
        }
        proptest::prop_assert_eq!(page.matches("</details>").count(), left, "{}\n\n{}", html, page);
        let last = page.lines().last().unwrap_or_default();
        proptest::prop_assert_eq!(last, format!("{}paragraph: behind", "  ".repeat(open)), "{}", html);
    }
}

/// What is told of a comment is what it says, without its signs. In a text with many others there is no room for it.
#[test]
fn a_comment_is_told_by_its_words() {
    let html = "a <!-- one -->\n\n<p>\n<!-- three\n-->\n</p>";
    for dialect in [Dialect::Markdown, Dialect::Obsidian] {
        let read = read_foreign(html, dialect, &mut Files::default(), 100).unwrap();
        let told = read.changed.told().iter();
        let told: Vec<_> = told.map(|it| (it.what, &*it.text, it.times)).collect();
        let removed = Changed::CommentRemoved;
        assert_eq!(told, [(removed, "one", 1), (removed, "three", 1)]);
    }
}

/// As GitHub, GitLab and this server write one.
#[test]
fn a_formula_can_be_code_between_two_signs() {
    for dialect in [Dialect::Markdown, Dialect::Obsidian, Dialect::Notion] {
        let is = |text: &str, expected: &str| is(text, dialect, expected, &[]);
        is("a $`x^2`$ b", "paragraph: a [x^2|math] b");
        is("a $`` `x` ``$ b", "paragraph: a [`x`|math] b");
        is("a $x`y$ b", "paragraph: a [x`y|math] b");
        is("a $`z$ b", "paragraph: a [`z|math] b");
        // As one they would be another formula, or none that can be drawn.
        is("$\\alpha$$x$y", "paragraph: [\\alpha|math] [x|math]y");
        is(
            "$a$**$b$** $c$",
            "paragraph: [a|math][ |bold][b|bold,math] [c|math]",
        );
        is(
            "[$`x`$](https://a.org)",
            "paragraph: [x|math,https://a.org]",
        );
    }
}
