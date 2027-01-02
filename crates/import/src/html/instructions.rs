//! What people have written between the tags of a note and a parser would not show, found before the markup is parsed.
//!
//! To the HTML standard a `<?` begins a comment that ends at the next `>`, so a parser hides PHP, and cuts it at the
//! first `->` in it. Here it becomes an element of its own, with the code in it as text. And whatever only looks like the
//! beginning of a tag, such as `a <b and c`, is made text, or everything up to the next `>` would be gone. This is one
//! pass over the markup that follows the parser from tag to tag.

use std::borrow::Cow;

use super::foreign::{Around, Tag};
use super::tags::{End, Values, end_of_tag, names, php, starts_php};
use super::work::Work;

/// The element that PHP is put into. Unlike a `<pre>`, it does not end the paragraph around it.
pub(super) const PHP_ELEMENT: &str = "x-php";

const START: &str = "<x-php class=language-php>";
const END: &str = "</x-php>";

/// Elements whose content is text, whatever it looks like.
const RAW: [&str; 8] = [
    "iframe", "noembed", "noframes", "script", "style", "textarea", "title", "xmp",
];

/// How much longer any markup may get. Longer markup gets twice as long at most, which is far more than code needs.
const LEAST_GROWTH: usize = 64 * 1024;

/// Longest name of an entity.
const LONGEST_ENTITY: usize = 32;

/// How many bytes may be looked at for each one of the markup. Each is looked at less than
/// eight times, whichever five of the pieces that the tests are made of are repeated.
const WORK_PER_BYTE: usize = 8;

/// How many more copies of the markup there are for a while if anything in it changes, longer ones among them.
const COPIES: usize = 4;

/// The markup with all of these words where a parser finds them, and without what Word writes for itself. With it comes how
/// much of `room` is left. `None` if that is not enough.
pub(super) fn keep_words(html: &str, room: usize) -> Option<(Cow<'_, str>, usize)> {
    let left = room.checked_sub(COPIES.saturating_mul(html.len()));
    let mut reader = Reader::new(html, left.map_or(Room::TooLittle, |_left| Room::Enough));
    reader.read();
    match (reader.room, reader.copied.len() == html.len()) {
        (Room::Lacked, _) => None,
        (Room::Enough | Room::TooLittle, true) => Some((Cow::Borrowed(html), room)),
        (Room::Enough | Room::TooLittle, false) => {
            reader.kept.push_str(reader.copied);
            Some((Cow::Owned(reader.kept), left?))
        }
    }
}

/// Whether there is memory for a change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Room {
    Enough,
    /// Nobody has to know as long as nothing changes.
    TooLittle,
    /// Something had to change.
    Lacked,
}

/// What the text at some point of the markup is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Place {
    Text,
    /// In a `<code>` or the like within a line.
    InlineCode,
    /// In a `<pre>`.
    Code,
}

impl Place {
    /// Where the text is behind this tag.
    fn after(self, tag: Tag, name: &str) -> Self {
        let is = |names: &[&str]| names.iter().any(|known| known.eq_ignore_ascii_case(name));
        match (self, tag) {
            (_, Tag::Start) if is(&["pre"]) => Self::Code,
            (_, Tag::End) if is(&["pre"]) => Self::Text,
            (Self::Text, Tag::Start) if is(&INLINE_CODE) => Self::InlineCode,
            (Self::InlineCode, Tag::End) if is(&INLINE_CODE) => Self::Text,
            (same, Tag::Start | Tag::End) => same,
        }
    }
}

/// Elements whose text is code within a line.
const INLINE_CODE: [&str; 4] = ["code", "kbd", "samp", "tt"];

/// What begins with `<?`.
#[derive(Debug, Clone, Copy)]
enum Instruction {
    Php,
    Xml,
    Other,
}

impl Instruction {
    fn of(markup: &str) -> Self {
        if starts_php(markup) {
            Self::Php
        } else if is_declaration(markup) {
            Self::Xml
        } else {
            Self::Other
        }
    }
}

/// Where the note ends in the page that the exporter has put around it.
fn note_end(html: &str) -> usize {
    let mut rest = html.trim_end();
    for tag in ["</html>", "</body>", "</div>", "</div>"] {
        let Some(before) = rest.strip_suffix(tag) else {
            break;
        };
        rest = before.trim_end();
    }
    rest.len()
}

struct Reader<'a> {
    /// What has not been looked at.
    rest: &'a str,
    /// The same, with what was looked at and is still to be copied.
    copied: &'a str,
    kept: String,
    /// How much longer the markup may still get.
    growth: usize,
    note_end: usize,
    whole: usize,
    place: Place,
    around: Around,
    values: Values,
    room: Room,
    /// Every search is charged here. Past the limit, the rest stays as it is.
    work: Work,
}

impl<'a> Reader<'a> {
    fn new(html: &'a str, room: Room) -> Self {
        Self {
            rest: html,
            copied: html,
            kept: String::new(),
            growth: LEAST_GROWTH.max(html.len()),
            note_end: note_end(html),
            whole: html.len(),
            place: Place::Text,
            around: Around::default(),
            values: Values::default(),
            room,
            work: Work::for_markup(html.len(), WORK_PER_BYTE),
        }
    }

    fn read(&mut self) {
        while self.step().is_some() && !self.work.is_exceeded() {}
    }

    /// Searches what has not been looked at. One that finds nothing has looked at all of it.
    fn search(&self, end: impl FnOnce(&str) -> Option<usize>) -> Option<usize> {
        let found = end(self.rest);
        self.work.charge(1 + found.unwrap_or(self.rest.len()));
        found
    }

    fn skip_to(&mut self, end: impl FnOnce(&str) -> Option<usize>) -> Option<()> {
        let end = self.search(end)?;
        self.skip(end)
    }

    /// Goes past the next tag, comment or piece of code. `None` if there is none.
    fn step(&mut self) -> Option<()> {
        self.skip_to(|rest| rest.find('<'))?;
        let markup = self.rest;
        let next = markup.as_bytes().get(1)?;
        match next {
            b'?' => self.instruction(markup),
            b'!' if markup.starts_with("<!--") => self.skip_to(comment_end),
            b'!' => self.skip_to(bogus_end),
            b'/' if !starts_with_letter(markup.get(2..)?) => self.skip_to(bogus_end),
            b'/' => self.tag(Tag::End, markup),
            _ if starts_with_letter(markup.get(1..)?) => self.tag(Tag::Start, markup),
            _ => self.skip(1),
        }
    }

    /// Goes on so many bytes further. What is there stays as it is.
    fn skip(&mut self, bytes: usize) -> Option<()> {
        self.rest = self.rest.get(bytes..)?;
        Some(())
    }

    /// Has `text` stand in the place of the next `bytes`.
    fn replace(&mut self, bytes: usize, text: [&str; 3]) -> Option<()> {
        if self.room != Room::Enough {
            self.room = Room::Lacked;
            return None;
        }
        let length = text.iter().map(|part| part.len()).sum();
        self.growth = (self.growth + bytes).checked_sub(length)?;
        let before = self.copied.len() - self.rest.len();
        self.kept.push_str(self.copied.get(..before)?);
        self.kept.extend(text);
        self.skip(bytes)?;
        self.copied = self.rest;
        Some(())
    }

    fn tag(&mut self, tag: Tag, markup: &'a str) -> Option<()> {
        let is_after = |c: char| c.is_ascii_whitespace() || matches!(c, '<' | '>');
        let length = self.search(|rest| rest.get(1..)?.find(is_after).map(|at| at + 1));
        let start = match tag {
            Tag::Start => 1,
            Tag::End => 2,
        };
        let name = markup.get(start..length.unwrap_or(markup.len()))?;
        let name = name.split('/').next()?;
        let end = match self.room {
            Room::Enough => {
                let place = self.whole - self.rest.len();
                self.values.end_of_tag(place, self.rest)
            }
            // The first one without an end is the last that is looked at.
            Room::TooLittle | Room::Lacked => end_of_tag(self.rest),
        };
        self.work.charge(match end {
            End::At(bytes) | End::Never(bytes) => bytes,
        });
        match end {
            End::At(bytes) => {
                self.around
                    .go_past(tag, name, markup.get(..bytes).unwrap_or(markup));
                self.skip(bytes)?;
            }
            End::Never(_) => return self.replace(1, ["", "&lt;", ""]),
        }
        self.place = self.place.after(tag, name);
        match (tag, RAW.iter().find(|raw| raw.eq_ignore_ascii_case(name))) {
            (Tag::Start, Some(raw)) if self.around.is_html() => {
                self.skip_to(|rest| raw_end(rest, raw))
            }
            (Tag::Start | Tag::End, _) => Some(()),
        }
    }

    /// Something that begins with `<?`, which `markup` does.
    fn instruction(&mut self, markup: &'a str) -> Option<()> {
        let place = self.place;
        let instruction = Instruction::of(markup);
        let length = match instruction {
            Instruction::Php => {
                let start = self.whole - markup.len();
                let to_end = self.note_end.checked_sub(start)?;
                let (length, looked_at) = php(markup.get(..to_end)?, place);
                // Once for the mark at its end, and a few times for what is in it.
                self.work.charge(3 * looked_at);
                length
            }
            Instruction::Xml => self.search(bogus_end)?,
            Instruction::Other => return self.skip_to(bogus_end),
        };
        let piece = markup.get(..length)?;
        let is_part = match place {
            // It is part of the code already.
            Place::Code => true,
            // In a line, that has room for one line.
            Place::InlineCode => !piece.contains('\n'),
            Place::Text => false,
        };
        if !is_part && !matches!(instruction, Instruction::Php) {
            return self.replace(length, [""; 3]);
        }
        let text = self.as_text(piece)?;
        match is_part {
            true => self.replace(length, ["", &text, ""]),
            false => self.replace(length, [START, &text, END]),
        }
    }

    /// Code as markup that is read as this text. Whoever has written an entity in it means what that stands for. `None`
    /// if that would be too long.
    fn as_text(&self, code: &str) -> Option<String> {
        self.work.charge(2 * code.len());
        let longer = code.bytes().map(|byte| match byte {
            b'<' => "&lt;".len() - 1,
            b'&' => "&amp;".len() - 1,
            _ => 0,
        });
        if longer.sum::<usize>() > self.growth {
            return None;
        }
        let mut text = String::with_capacity(code.len());
        for (at, c) in code.char_indices() {
            match c {
                '<' => text.push_str("&lt;"),
                '&' if !starts_entity(code.get(at + 1..).unwrap_or_default()) => {
                    text.push_str("&amp;");
                }
                c => text.push(c),
            }
        }
        Some(text)
    }
}

/// Where a comment ends that is none to its author.
fn bogus_end(markup: &str) -> Option<usize> {
    markup.find('>').map(|end| end + 1)
}

/// Whether an XML declaration begins here, which no person writes: Word does, and programs do at the top of a file.
fn is_declaration(markup: &str) -> bool {
    let after = markup.get("<?xml".len()..).unwrap_or_default();
    let says = after.trim_ascii_start();
    let is_known = says.starts_with("version") || says.starts_with("encoding");
    names(markup, "<?xml") && (after.starts_with(':') || is_known)
}

fn starts_with_letter(text: &str) -> bool {
    text.starts_with(|c: char| c.is_ascii_alphabetic())
}

/// Whether what follows a `&` makes it an entity, with the semicolon that ends one.
fn starts_entity(after: &str) -> bool {
    let is_part = |byte: &u8| byte.is_ascii_alphanumeric() || *byte == b'#';
    let name = after.bytes().take(LONGEST_ENTITY);
    let length = name.take_while(is_part).count();
    length > 0 && after.as_bytes().get(length) == Some(&b';')
}

/// Where the comment at the start of `markup` ends.
fn comment_end(markup: &str) -> Option<usize> {
    let ends = markup.match_indices('>').map(|(at, _)| at + 1);
    let mut ends = ends.filter(|end| {
        let comment = markup.get(2..*end).unwrap_or_default();
        comment.ends_with("-->") || comment.ends_with("--!>") && comment.len() > 5
    });
    ends.next()
}

/// Where the end tag of `element` begins.
fn raw_end(content: &str, element: &str) -> Option<usize> {
    let mut ends = content.match_indices("</").map(|(at, _)| at);
    ends.find(|at| {
        let name = content.get(at + 2..at + 2 + element.len());
        name.is_some_and(|name| name.eq_ignore_ascii_case(element))
    })
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    /// The code in it, each piece between brackets, and everything else as it is.
    fn kept(html: &str) -> String {
        let (kept, _) = keep_words(html, usize::MAX).unwrap();
        kept.replace(START, "[").replace(END, "]")
    }

    #[test]
    fn code_between_tags_becomes_an_element() {
        for (html, expected) in [
            (
                "<p>a</p><?php if ($a > 1) { echo 'b'; } ?><p>c</p>",
                "<p>a</p>[&lt;?php if ($a > 1) { echo 'b'; } ?>]<p>c</p>",
            ),
            ("<?= $a->b ?>x", "[&lt;?= $a->b ?>]x"),
            ("<?PHP\necho 1;\n", "[&lt;?PHP\necho 1;]\n"),
            (
                "<div><?php a(); </div>\n</body>\n </html>\n",
                "<div>[&lt;?php a();] </div>\n</body>\n </html>\n",
            ),
            (
                "<p><code><?php</code> a <code>b <?= c ?></code></p>",
                "<p><code>&lt;?php</code> a <code>b &lt;?= c ?></code></p>",
            ),
            (
                "<code><?php\na() ?></code>",
                "<code>[&lt;?php\na() ?>]</code>",
            ),
            (
                "<pre><code>a</code><?php b\n</pre>",
                "<pre><code>a</code>&lt;?php b\n</pre>",
            ),
            // No tag, though it looks like one.
            ("a <b and <i>c</i>", "a &lt;b and <i>c</i>"),
            (
                "<a href=\"b>c <p class=\"d\">",
                "&lt;a href=\"b>c <p class=\"d\">",
            ),
            ("a <b", "a &lt;b"),
            (
                "<svg><title>a <b</title></svg>",
                "<svg><title>a &lt;b</title></svg>",
            ),
            // The end of what is not open ends nothing, and in a formula no element is only text.
            (
                "<math></svg><noframes><b x ",
                "<math></svg><noframes>&lt;b x ",
            ),
            (
                "<svg><math></svg><title><b x</title>",
                "<svg><math></svg><title><b x</title>",
            ),
            ("<svg/><title><b x</title>", "<svg/><title><b x</title>"),
            (
                "<svg x=a/><title><b x</title>",
                "<svg x=a/><title>&lt;b x</title>",
            ),
            ("<p <?php a ?>", "&lt;p [&lt;?php a ?>]"),
            (
                "<pre><?xml version=\"1.0\"?></pre><a",
                "<pre>&lt;?xml version=\"1.0\"?></pre>&lt;a",
            ),
            // What was an entity still is one, and no other text becomes one.
            (
                "<?php a(&quot;b&quot;) && c('?x=1&copy=2') ?>",
                "[&lt;?php a(&quot;b&quot;) &amp;&amp; c('?x=1&amp;copy=2') ?>]",
            ),
            // In code that is marked as such, it is a part of that.
            (
                "<PRE class=x>a <?php b ?> c</PRE><?php d ?>",
                "<PRE class=x>a &lt;?php b ?> c</PRE>[&lt;?php d ?>]",
            ),
            (
                "<pre><code><?php a->b;\n</code></pre><p>c</p><pre><?php d</pre>?>",
                "<pre><code>&lt;?php a->b;\n</code></pre><p>c</p><pre>&lt;?php d</pre>?>",
            ),
            (
                "<pre><?xml version=\"1.0\"?></pre>",
                "<pre>&lt;?xml version=\"1.0\"?></pre>",
            ),
        ] {
            assert_eq!(kept(html), expected, "{html}");
        }
    }

    #[test]
    fn what_word_writes_for_itself_is_gone() {
        assert_eq!(
            kept("a<?xml:namespace prefix = o ns = \"urn:x\" />b<?xml version=\"1.0\"?>c"),
            "abc"
        );
    }

    #[test]
    fn everything_else_stays() {
        for html in [
            "no code",
            "<? echo 1 ?>",
            "<?phpinfo ?>",
            "<?xml-stylesheet href=x?>",
            "<?xml without an end",
            "<?xml is how it begins>",
            "<a title=\"<?php a ?>\">b</a>",
            "<a title='<?= a ?>' x=<?=b>c</a>",
            "<!-- > <?php a ?> -->",
            "<!doctype <?php a ?>",
            "</ <?php a ?>",
            "<script>'</p><?php a ?>'</script>",
            "<TEXTAREA><?php a ?></textarea>",
            "<title><?php a ?></title>",
            "<!-- <?php a ?>",
        ] {
            assert!(
                matches!(keep_words(html, 0), Some((Cow::Borrowed(it), 0)) if it == html),
                "{html}"
            );
        }
        // What comes after any of these is code again.
        for before in [
            "<!-->",
            "<!--->",
            "<!-- --!>",
            "<!--a-->",
            "a < b ",
            "<script></script>",
            "<p x'>",
        ] {
            assert_eq!(
                kept(&format!("{before}<?=1?>")),
                format!("{before}[&lt;?=1?>]")
            );
        }
    }

    #[test]
    fn markup_does_not_grow_without_bounds() {
        for piece in ["<?=?>", "<?php &&&&&&&&&&&&&&&&&&&&&&&& ?>"] {
            let html = piece.repeat(100_000);
            let (kept, _) = keep_words(&html, usize::MAX).unwrap();
            assert!(
                kept.len() > html.len() && kept.len() <= html.len() * 2,
                "{piece}"
            );
            assert!(kept.ends_with(piece));
        }
    }

    /// Markup of a few pieces over and over, each of which has something searched for that may be far away, or nowhere.
    fn hostile() -> impl Strategy<Value = String> {
        let pieces = vec![
            "<?php ", "<?= ", "<?xml ", "<? ", "?>", ">", "<pre>", "</pre>", "</code>", "<!--",
            "-->", "--", "<title>", "</title>", "</", "<a b=\"", "\"", "'", "<a ", "<b>", "</b>",
            "<", "&", "x ", "/", "=",
        ];
        let some = prop::collection::vec(prop::sample::select(pieces), 1..6);
        (some.clone(), some).prop_map(|(often, last)| {
            let often = often.concat();
            let times = 200_000 / often.len();
            format!("{}{}", often.repeat(times), last.concat())
        })
    }

    proptest! {
        #![proptest_config(ProptestConfig {
            failure_persistence: None,
            ..ProptestConfig::default()
        })]

        /// The limit on work is what holds for certain. That nothing reaches it says that the reading is one pass, so
        /// no PHP is given up because of what stands before it.
        #[test]
        fn no_markup_has_anything_looked_at_again_and_again(html in hostile()) {
            let mut reader = Reader::new(&html, Room::Enough);
            reader.read();
            prop_assert!(!reader.work.is_exceeded(), "{:.80}", html);
        }
    }

    #[test]
    fn code_without_an_end_is_not_searched_for_one_again() {
        let html = "<pre><?php a</pre>".repeat(20_000);
        assert_eq!(kept(&html), "<pre>&lt;?php a</pre>".repeat(20_000));
    }

    /// Each of these tags has no end, and that is known only at the end of all: the quote that could be the one of a value is closed
    /// by the tag behind it, which opens another one.
    #[test]
    fn tags_without_an_end_are_not_read_to_the_end_each() {
        for piece in ["<a \"=\"", "<a '='", "<a \"=\"'", "<a '='\"", "<a =\"<b ='"] {
            let html = piece.repeat(200_000 / piece.len());
            let mut reader = Reader::new(&html, Room::Enough);
            reader.read();
            assert!(!reader.work.is_exceeded(), "{piece}");
            // Whatever stands behind them is found.
            let kept = kept(&format!("{html}<?php a() ?>"));
            assert!(kept.ends_with("[&lt;?php a() ?>]"), "{piece}");
        }
    }
}
