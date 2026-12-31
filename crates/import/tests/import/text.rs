//! No text is lost, whatever the markup.
//!
//! The expected text comes from the generator, which makes up unique words and writes down their
//! order while it writes the markup. Nothing here depends on how the crate, or the HTML parser in
//! it, understands that markup.

use anyhow::Result;
use proptest::prelude::*;
use zettel_import::{ConvertedNote, Warning};

use crate::properties::config;
use crate::support::convert;

/// A piece of a made-up note.
#[derive(Debug, Clone)]
enum Piece {
    Word,
    /// An image that is not in the export, so that only its alternative text remains.
    LostImage,
    /// An image attached to the note.
    Image,
    Comment,
    /// Between tags, where a parser would hide it.
    Php,
    /// Ordinary content between two pieces of markup.
    In(&'static str, &'static str, Vec<Piece>),
    /// A table, and the number of words in its caption, which follows the table in the markup and
    /// precedes it in the document.
    Table(Vec<Piece>, usize),
    Code(Vec<Piece>),
}

/// Markup under construction, and the words in it.
#[derive(Debug, Default)]
struct Written {
    html: String,
    words: usize,
    /// Inside a code block, which keeps the order of the markup.
    in_code: bool,
    /// The words that must appear in the document, in this order.
    text: Vec<String>,
    /// The words in comments, which must be mentioned in warnings.
    comments: Vec<String>,
}

impl Written {
    fn word(&mut self) -> String {
        self.words += 1;
        format!("w{}x", self.words)
    }

    fn all(&mut self, pieces: &[Piece]) {
        for (position, piece) in pieces.iter().enumerate() {
            // Words next to each other stay apart in any case. No space is written at the edges
            // of an element, so a missing line break would make two words into one.
            if position > 0 {
                self.html.push(' ');
            }
            self.piece(piece);
        }
    }

    fn piece(&mut self, piece: &Piece) {
        match piece {
            Piece::Word => {
                let word = self.word();
                self.html.push_str(&word);
                self.text.push(word);
            }
            Piece::LostImage | Piece::Image => {
                let word = self.word();
                let source = match matches!(piece, Piece::Image) {
                    true => "Home_photo.png",
                    false => "nowhere.png",
                };
                self.html
                    .push_str(&format!("<img src=\"{source}\" alt=\"{word}\">"));
                self.text.push(word);
            }
            Piece::Comment => {
                let word = self.word();
                self.html.push_str(&format!("<!-- {word} -->"));
                self.comments.push(word);
            }
            Piece::Php => {
                let word = self.word();
                self.html.push_str(&format!("<?php $a->b; {word} ?>"));
                self.text.push(word);
            }
            Piece::In(open, close, inner) => {
                self.html.push_str(open);
                self.all(inner);
                self.html.push_str(close);
            }
            Piece::Table(cell, caption) => {
                self.html
                    .push_str("<figure class=\"table\"><table><tr><td>");
                let start = self.text.len();
                self.all(cell);
                self.html.push_str("</td><th>");
                self.piece(&Piece::Word);
                let cells = self.text.split_off(start);
                self.html.push_str("</th></tr></table><figcaption>");
                self.all(&vec![Piece::Word; *caption]);
                self.html.push_str("</figcaption></figure>");
                let after_caption = match self.in_code {
                    true => start,
                    false => self.text.len(),
                };
                self.text.splice(after_caption..after_caption, cells);
            }
            Piece::Code(inner) => {
                self.html
                    .push_str("<pre><code class=\"language-text-x-sh\">");
                let start = self.text.len();
                let outer = std::mem::replace(&mut self.in_code, true);
                self.all(inner);
                self.in_code = outer;
                self.html.push_str("</code></pre>");
                // Images follow the code they were in, which is the outer one if there are two.
                if outer {
                    return;
                }
                let (images, words): (Vec<_>, Vec<_>) = self
                    .text
                    .split_off(start)
                    .into_iter()
                    .partition(|word| self.html.contains(&format!("alt=\"{word}\"")));
                self.text.extend(words);
                self.text.extend(images);
            }
        }
    }
}

const ELEMENTS: [(&str, &str); 26] = [
    ("<p>", "</p>"),
    ("<div>", "</div>"),
    ("<h3>", "</h3>"),
    ("<strong>", "</strong>"),
    ("<span class=\"x\">", "</span>"),
    ("<a href=\"https://a.example\">", "</a>"),
    ("<a href=\"Nowhere.html\">", "</a>"),
    ("<a href=\"javascript:x\">", "</a>"),
    ("<ul><li>", "</li></ul>"),
    ("<ul><li></li><li>", "</li></ul>"),
    ("<ol start=\"3\"><li>", "</li></ol>"),
    (
        "<ul class=\"todo-list\"><li><label><input type=\"checkbox\"><span>",
        "</span></label></li></ul>",
    ),
    ("<blockquote>", "</blockquote>"),
    ("<aside class=\"admonition tip\">", "</aside>"),
    ("<aside>", "</aside>"),
    ("<details><summary>", "</summary></details>"),
    ("<details><summary></summary>", "</details>"),
    ("<table><tr><td>", "</td></tr></table>"),
    ("<table><caption>", "</caption><tr><td></td></tr></table>"),
    ("<table><caption>", "</caption></table>"),
    (
        "<figure class=\"image\"><img src=\"Home_photo.png\"><figcaption>",
        "</figcaption></figure>",
    ),
    ("<figure><figcaption>", "</figcaption></figure>"),
    ("<section class=\"trilium-tab\">", "</section>"),
    (
        "<figure class=\"include-note\" data-note-id=\"child\">",
        "</figure>",
    ),
    ("<x-unknown>", "</x-unknown>"),
    ("<sup>", "</sup>"),
];

fn pieces() -> impl Strategy<Value = Vec<Piece>> {
    let leaf = prop_oneof![
        6 => Just(Piece::Word),
        1 => Just(Piece::LostImage),
        1 => Just(Piece::Image),
        1 => Just(Piece::Comment),
        1 => Just(Piece::Php),
    ];
    let piece = leaf.prop_recursive(8, 64, 5, |inner| {
        let several = prop::collection::vec(inner, 1..5);
        prop_oneof![
            8 => (prop::sample::select(ELEMENTS.to_vec()), several.clone())
                .prop_map(|((open, close), inner)| Piece::In(open, close, inner)),
            1 => (several.clone(), 1..4_usize)
                .prop_map(|(cell, caption)| Piece::Table(cell, caption)),
            1 => several.prop_map(Piece::Code),
        ]
    });
    prop::collection::vec(piece, 1..4)
}

fn is_made_up(word: &str) -> bool {
    word.contains(|c: char| c.is_ascii_digit())
}

/// The made-up words of a document in order, or whatever they were run together with.
fn words(note: &ConvertedNote) -> Vec<String> {
    let text = note.document.plain_text();
    text.split_whitespace()
        .filter(|word| is_made_up(word))
        .map(str::to_owned)
        .collect()
}

fn comments(note: &ConvertedNote) -> Vec<String> {
    note.warnings
        .iter()
        .filter_map(|counted| {
            if let Warning::CommentRemoved { text } = &counted.warning {
                return Some(text.clone());
            }
            None
        })
        .collect()
}

fn sorted(mut words: Vec<String>) -> Vec<String> {
    words.sort();
    words
}

#[test]
fn a_fixed_example() -> Result<()> {
    let mut written = Written::default();
    written.all(&[
        Piece::Table(vec![Piece::Word], 1),
        Piece::Code(vec![
            Piece::LostImage,
            Piece::In("<div>", "</div>", vec![Piece::Word]),
            Piece::In("<div>", "</div>", vec![Piece::Word, Piece::Comment]),
        ]),
    ]);
    assert_eq!(written.text, ["w3x", "w1x", "w2x", "w5x", "w6x", "w4x"]);
    let note = convert(&written.html)?;
    assert_eq!(words(&note), written.text);
    assert_eq!(comments(&note), ["w7x"]);
    Ok(())
}

proptest! {
    #![proptest_config(config(256))]

    #[test]
    fn every_word_is_kept_in_order(pieces in pieces()) {
        let mut written = Written::default();
        written.all(&pieces);
        let note = convert(&written.html).unwrap();
        prop_assert_eq!(words(&note), written.text, "{}", written.html);
        prop_assert_eq!(sorted(comments(&note)), sorted(written.comments));
    }

    #[test]
    fn the_fallback_keeps_every_word(pieces in pieces()) {
        let mut written = Written {
            html: "<div>".repeat(200),
            ..Written::default()
        };
        written.all(&pieces);
        let note = convert(&written.html).unwrap();
        prop_assert!(note.warnings.iter().any(|w| w.warning == Warning::MarkupTooComplex));
        prop_assert_eq!(sorted(words(&note)), sorted(written.text), "{}", written.html);
        prop_assert_eq!(comments(&note).is_empty(), written.comments.is_empty());
    }

    /// Tags opened and closed at random. The order can change, because the HTML standard moves
    /// misplaced content, but every word must still be there.
    #[test]
    fn malformed_markup_keeps_every_word(soup in soup()) {
        let mut html = String::new();
        let mut expected = Vec::new();
        for (number, piece) in soup.iter().enumerate() {
            if piece.contains('@') {
                expected.push(format!("w{number}x"));
            }
            html.push_str(&piece.replace('@', &format!("w{number}x")));
        }
        let text = convert(&html).unwrap().document.plain_text();
        for word in expected {
            prop_assert!(text.contains(&word), "{word} is not in {text}\n{html}");
        }
    }
}

/// What the test above has found: a formula goes on behind the end of a drawing, and a paragraph ends it.
#[test]
fn words_behind_a_formula_are_kept() -> Result<()> {
    for (html, text) in [
        ("<math></svg><noframes><b w3x ", "<b w3x"),
        ("<math>w1x<p><svg></math><noframes><b w3x ", "w1x\n<b w3x"),
    ] {
        assert_eq!(convert(html)?.document.plain_text(), text, "{html}");
    }
    Ok(())
}

/// Pieces of markup in any order; an `@` stands for a word.
fn soup() -> impl Strategy<Value = Vec<String>> {
    let tag = prop::sample::select(vec![
        "p",
        "div",
        "h2",
        "ul",
        "ol",
        "li",
        "b",
        "i",
        "a",
        "a href=x",
        "a href=#root/x/y",
        "table",
        "caption",
        "colgroup",
        "col",
        "tr",
        "td",
        "th",
        "tbody",
        "figure",
        "figcaption",
        "pre",
        "code",
        "blockquote",
        "aside class=admonition",
        "details",
        "summary",
        "section",
        "section data-url=x",
        "span",
        "select",
        "option",
        "template",
        "svg",
        "desc",
        "math",
        "mi",
        "textarea",
        "noscript",
        "body",
        "frameset",
        "noframes",
        "button",
        "form",
        "br",
        "hr",
        "input",
        "dl",
        "dt",
        "iframe src=x",
        "video",
        "ruby",
        "rt",
        "x-y",
    ]);
    let piece = prop_oneof![
        2 => Just("@".to_owned()),
        1 => Just("<img src=nowhere alt=@>".to_owned()),
        // They only look like tags.
        1 => Just("<b @ ".to_owned()),
        1 => Just("<a href=\"@ ".to_owned()),
        1 => Just("<?php @ ".to_owned()),
        4 => tag.clone().prop_map(|tag| format!("<{tag}>")),
        2 => tag.prop_map(|tag| format!("</{}>", tag.split(' ').next().unwrap_or(tag))),
    ];
    prop::collection::vec(piece, 0..50)
}
