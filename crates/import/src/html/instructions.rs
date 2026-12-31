//! PHP that stands between the tags of a note, found before the markup is parsed.
//!
//! To the HTML standard a `<?` begins a comment that ends at the next `>`, so a parser hides the code, and cuts it at the
//! first `->` in it. Here it becomes an element of its own, with the code in it as text. This is one pass over the
//! markup that follows the parser from tag to tag, and gives up where that would see no further tag either.

use std::borrow::Cow;

use super::strip::tag_end;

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

/// The markup with its PHP as elements, and without what Word writes for itself.
pub(super) fn keep_php(html: &str) -> Cow<'_, str> {
    if !html.contains("<?") {
        return Cow::Borrowed(html);
    }
    let mut reader = Reader {
        rest: html,
        copied: html,
        kept: String::new(),
        growth: LEAST_GROWTH.max(html.len()),
        note_end: note_end(html),
        whole: html.len(),
        is_in_pre: false,
    };
    while reader.step().is_some() {}
    if reader.copied.len() == html.len() {
        return Cow::Borrowed(html);
    }
    reader.kept.push_str(reader.copied);
    Cow::Owned(reader.kept)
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
    is_in_pre: bool,
}

impl<'a> Reader<'a> {
    /// Goes past the next tag, comment or piece of code. `None` if there is none.
    fn step(&mut self) -> Option<()> {
        self.skip(self.rest.find('<')?)?;
        let markup = self.rest;
        let next = markup.as_bytes().get(1)?;
        match next {
            b'?' => self.instruction(markup),
            b'!' if markup.starts_with("<!--") => self.skip(comment_end(markup)?),
            b'!' => self.skip(markup.find('>')? + 1),
            b'/' if !starts_with_letter(markup.get(2..)?) => self.skip(markup.find('>')? + 1),
            b'/' => self.tag(markup, 2),
            _ if starts_with_letter(markup.get(1..)?) => self.tag(markup, 1),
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
        let length = text.iter().map(|part| part.len()).sum();
        self.growth = (self.growth + bytes).checked_sub(length)?;
        let before = self.copied.len() - self.rest.len();
        self.kept.push_str(self.copied.get(..before)?);
        self.kept.extend(text);
        self.skip(bytes)?;
        self.copied = self.rest;
        Some(())
    }

    fn tag(&mut self, markup: &'a str, name: usize) -> Option<()> {
        let is_start = name == 1;
        let name = markup.get(name..)?;
        let length = name.find(|c: char| c.is_ascii_whitespace() || matches!(c, '/' | '>'));
        let name = name.get(..length?)?;
        self.skip(tag_end(markup)? + 1)?;
        if name.eq_ignore_ascii_case("pre") {
            self.is_in_pre = is_start;
        }
        match RAW.iter().find(|raw| raw.eq_ignore_ascii_case(name)) {
            Some(raw) if is_start => self.skip(raw_end(self.rest, raw)?),
            Some(_) | None => Some(()),
        }
    }

    /// Something that begins with `<?`, which `markup` does.
    fn instruction(&mut self, markup: &'a str) -> Option<()> {
        let is_php = names(markup, "<?php") || markup.starts_with("<?=");
        let length = match (is_php, names(markup, "<?xml")) {
            (true, _) => {
                let start = self.whole - markup.len();
                let to_end = self.note_end.checked_sub(start)?;
                markup.find("?>").map_or(to_end, |end| end + 2)
            }
            (false, true) => markup.find('>')? + 1,
            (false, false) => return self.skip(markup.find('>')? + 1),
        };
        let piece = markup.get(..length)?;
        if self.is_in_pre {
            // It is part of the code already, and ends with that: a file of PHP often has no `?>`.
            let piece = ["pre", "code"].iter().fold(piece, |piece, around| {
                let end = raw_end(piece, around);
                end.and_then(|end| piece.get(..end)).unwrap_or(piece)
            });
            let text = self.as_text(piece)?;
            return self.replace(piece.len(), ["", &text, ""]);
        }
        if !is_php {
            return self.replace(length, [""; 3]);
        }
        let text = self.as_text(piece)?;
        self.replace(length, [START, &text, END])
    }

    /// Code as markup that is read as this text. Whoever has written an entity in it means what that stands for. `None`
    /// if that would be too long.
    fn as_text(&self, code: &str) -> Option<String> {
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

fn starts_with_letter(text: &str) -> bool {
    text.starts_with(|c: char| c.is_ascii_alphabetic())
}

/// Whether `markup` begins with this and no longer name.
fn names(markup: &str, start: &str) -> bool {
    let begins = markup.get(..start.len());
    let next = markup.as_bytes().get(start.len());
    begins.is_some_and(|begins| begins.eq_ignore_ascii_case(start))
        && next.is_none_or(|next| !next.is_ascii_alphanumeric() && !matches!(next, b'-' | b'_'))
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
    use super::*;

    /// The code in it, each piece between brackets, and everything else as it is.
    fn kept(html: &str) -> String {
        keep_php(html).replace(START, "[").replace(END, "]")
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
            "<a title=\"<?php a ?>\">b</a>",
            "<a title='<?= a ?>' x=<?=b>c</a>",
            "<!-- > <?php a ?> -->",
            "<!doctype <?php a ?>",
            "</ <?php a ?>",
            "<script>'</p><?php a ?>'</script>",
            "<TEXTAREA><?php a ?></textarea>",
            "<title><?php a ?></title>",
            "<p <?php a ?>",
            "<!-- <?php a ?>",
        ] {
            assert!(
                matches!(keep_php(html), Cow::Borrowed(it) if it == html),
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
            let kept = keep_php(&html);
            assert!(
                kept.len() > html.len() && kept.len() <= html.len() * 2,
                "{piece}"
            );
            assert!(kept.ends_with(piece));
        }
    }
}
