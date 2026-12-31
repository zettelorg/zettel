//! The fallback for markup that is too complex to parse: drop the tags, keep the text, the
//! addresses and the alternative text of images.
//!
//! It is one pass with no state per nesting level. A search that fails is not repeated. In case an
//! input finds a way around that, the work is limited like any other: past the limit, the rest is
//! kept as it is, tags and all.

use super::kind::Kind;
use super::srcset;
use super::tags::{End, end_of_tag};
use super::work::Work;
use crate::links::{data_header, is_data};

/// Separates paragraphs in the collected text. HTML text cannot contain a NUL.
const BREAK: char = '\0';

/// The attributes whose values are kept.
const VALUES: [&str; 7] = [
    "alt",
    "data",
    "data-title",
    "data-url",
    "src",
    "url",
    "value",
];

/// Units of work per byte of markup. Each byte is looked at about ten times at most.
const WORK_PER_BYTE: usize = 32;

/// What is left of the markup.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Stripped {
    /// The text between the tags, one string per paragraph.
    pub(super) paragraphs: Vec<String>,
    /// What each file, picture or video written into the markup claimed to be. They are left out.
    pub(super) embedded: Vec<String>,
}

pub(super) fn strip(html: &str) -> Stripped {
    strip_within(html, Work::for_markup(html.len(), WORK_PER_BYTE))
}

fn strip_within(html: &str, work: Work) -> Stripped {
    let mut stripper = Stripper {
        rest: html,
        text: String::new(),
        embedded: Vec::new(),
        address: None,
        comments_end: true,
        raw_text_ends: true,
        quotes_end: true,
        awaits_title: true,
        work,
    };
    while stripper.step() {}
    stripper.end_link();
    let paragraphs = stripper
        .text
        .split(BREAK)
        .map(|text| {
            let words: Vec<&str> = text.split_ascii_whitespace().collect();
            decode_entities(&words.join(" "))
        })
        .filter(|text| !text.is_empty())
        .collect();
    Stripped {
        paragraphs,
        embedded: stripper.embedded,
    }
}

struct Stripper<'a> {
    rest: &'a str,
    text: String,
    embedded: Vec<String>,
    /// The address of the link that is open, to be written where it closes.
    address: Option<&'a str>,
    /// False once a search for `-->`, for `</`, or for the end of a quoted value has failed, so
    /// that it is not repeated.
    comments_end: bool,
    raw_text_ends: bool,
    quotes_end: bool,
    /// The page's own title is still to come. Only the first one can be that.
    awaits_title: bool,
    work: Work,
}

impl<'a> Stripper<'a> {
    /// Handles the text up to the next tag, and that tag. Returns whether there may be more.
    fn step(&mut self) -> bool {
        if self.work.is_exceeded() {
            self.push_text(self.rest);
            return false;
        }
        let Some(start) = self.rest.find('<') else {
            self.push_text(self.rest);
            return false;
        };
        let (text, markup) = self.rest.split_at(start);
        self.push_text(text);
        if !starts_tag(markup) {
            self.push_text("<");
            self.rest = markup.get(1..).unwrap_or_default();
            return true;
        }
        if markup.starts_with("<!--") && self.skip_comment(markup) {
            return true;
        }
        let Some(end) = self.tag_end(markup) else {
            // Not a tag after all, and neither is anything after it.
            self.push_text(markup);
            return false;
        };
        let tag = markup.get(..=end).unwrap_or(markup);
        let is_declaration = tag.starts_with("<!");
        if !is_declaration && matches!(end_of_tag(tag), End::Never(at) if at < tag.len()) {
            // Another one begins in it, so these are words.
            self.push_text("<");
            self.rest = markup.get(1..).unwrap_or_default();
            return true;
        }
        self.rest = markup.get(end + 1..).unwrap_or_default();
        self.after_tag(markup.get(1..end).unwrap_or_default());
        true
    }

    fn push_text(&mut self, text: &str) {
        self.work.charge(1 + 2 * text.len());
        self.text.extend(text.chars().filter(|c| *c != BREAK));
    }

    /// Writes the value of an attribute as a word of its own.
    fn push_value(&mut self, value: &str) {
        if is_data(value) {
            // It is of no use as text.
            self.embedded.push(data_header(value));
        } else if !value.trim().is_empty() {
            self.text.push(' ');
            self.push_text(value);
            self.text.push(' ');
        }
    }

    fn end_link(&mut self) {
        if let Some(address) = self.address.take() {
            self.push_value(address);
        }
    }

    /// Where the tag at the start of `markup` ends. A `>` in a quoted value does not end it, unless
    /// that quote is never closed. Only after a `=` does a quote start a value; anywhere else, as in
    /// `<p x'>`, it means nothing. End tags and declarations have no values at all.
    fn tag_end(&mut self, markup: &str) -> Option<usize> {
        let has_values = markup
            .as_bytes()
            .get(1)
            .is_some_and(u8::is_ascii_alphabetic);
        if has_values && self.quotes_end {
            if let Some(end) = tag_end(markup) {
                self.work.charge(end);
                return Some(end);
            }
            // That was a look at everything that is left, which must not happen for every tag.
            self.work.charge(markup.len());
            self.quotes_end = false;
        }
        let end = markup.find('>');
        self.work.charge(end.unwrap_or(markup.len()));
        end
    }

    fn skip_comment(&mut self, markup: &'a str) -> bool {
        if !self.comments_end {
            return false;
        }
        match markup.split_once("-->") {
            Some((_, after)) => self.rest = after,
            None => self.comments_end = false,
        }
        self.work.charge(match self.comments_end {
            true => markup.len() - self.rest.len(),
            false => markup.len(),
        });
        self.comments_end
    }

    fn after_tag(&mut self, tag: &'a str) {
        let is_end = tag.starts_with('/');
        let name: String = tag
            .trim_start_matches('/')
            .chars()
            .take_while(char::is_ascii_alphanumeric)
            .take(16)
            .collect::<String>()
            .to_ascii_lowercase();
        if name == "a" {
            self.end_link();
            self.address = attribute(tag, "href").filter(|_| !is_end);
        }
        self.work.charge(VALUES.len() * tag.len());
        for name in VALUES {
            if let Some(value) = attribute(tag, name) {
                self.push_value(value);
            }
        }
        if name == "img" && attribute(tag, "src").is_none_or(|src| src.trim().is_empty()) {
            self.work.charge(2 * tag.len());
            let largest = attribute(tag, "srcset").and_then(srcset::largest);
            self.push_value(largest.unwrap_or_default());
        }
        // Any other starts a new line, or the words on either side of it would run together.
        if !Kind::runs_on(&name) {
            self.text.push(BREAK);
        }
        let is_title = name == "title" && std::mem::take(&mut self.awaits_title);
        if (is_title || matches!(name.as_str(), "script" | "style")) && !is_end {
            self.skip_raw_text();
        }
    }

    /// Skips the content of a script, a stylesheet or the page's own title.
    fn skip_raw_text(&mut self) {
        if !self.raw_text_ends {
            return;
        }
        match self.rest.split_once("</") {
            Some((_, after)) => {
                let after = after.split_once('>').map_or(after, |(_, rest)| rest);
                self.work.charge(self.rest.len() - after.len());
                self.rest = after;
            }
            None => {
                self.work.charge(self.rest.len());
                self.raw_text_ends = false;
            }
        }
    }
}

/// Where a tag ends if its quoted values are respected.
fn tag_end(markup: &str) -> Option<usize> {
    let mut quote = None;
    let mut previous = b' ';
    for (position, byte) in markup.bytes().enumerate() {
        match (quote, byte) {
            (None, b'>') => return Some(position),
            (None, b'"' | b'\'') if previous == b'=' => quote = Some(byte),
            (Some(open), _) if open == byte => quote = None,
            _ => {}
        }
        if !byte.is_ascii_whitespace() {
            previous = byte;
        }
    }
    None
}

/// What begins with `<?` is none: PHP is an element by now, and the rest is what somebody wrote.
fn starts_tag(markup: &str) -> bool {
    match markup.as_bytes() {
        [_, b'/', next, ..] | [_, next, ..] if next.is_ascii_alphabetic() => true,
        [_, next, ..] => *next == b'!',
        _ => false,
    }
}

/// The value of an attribute in the text of a tag.
fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    tag.match_indices(name).find_map(|(start, _)| {
        let before = tag.get(..start)?.chars().next_back()?;
        if !before.is_ascii_whitespace() && !matches!(before, '"' | '\'' | '/') {
            return None;
        }
        let value = tag
            .get(start + name.len()..)?
            .trim_start()
            .strip_prefix('=')?
            .trim_start();
        match value.chars().next()? {
            quote @ ('"' | '\'') => value.get(1..)?.split(quote).next(),
            _ => value.split_ascii_whitespace().next(),
        }
    })
}

/// Decodes the entities that stand for markup characters. Any other stays readable as written.
fn decode_entities(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&nbsp;", "\u{A0}")
        .replace("&amp;", "&")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paragraphs(html: &str) -> Vec<String> {
        strip(html).paragraphs
    }

    #[test]
    fn past_the_limit_the_rest_is_kept_as_it_is() {
        let work = Work::for_markup(0, 0);
        work.charge(Work::for_markup(0, 0).left() - 10);
        let stripped = strip_within("<p>one</p><p>two</p>", work);
        assert_eq!(stripped.paragraphs.join(" "), "one <p>two</p>");
    }

    #[test]
    fn a_failed_search_for_the_end_of_a_tag_is_not_repeated() {
        // Every quote is closed, but no tag is.
        let html = "<a b=\">\"".repeat(20_000);
        let work = Work::for_markup(html.len(), WORK_PER_BYTE);
        strip_within(&html, work);
        assert_eq!(paragraphs("<a b=\">\"<a b=\">\"x"), ["\"\"x"]);
        assert_eq!(paragraphs("<script>a</script no end"), ["script no end"]);
    }

    #[test]
    fn keeps_text_and_drops_markup() {
        assert_eq!(
            paragraphs(
                "<style>.a{}</style><!-- <p>no --><p class=\"x\">a <b>b</b>c<p>1 &lt; 2 &amp;amp;\
                 <script>bad()</script><br>d"
            ),
            ["a bc", "1 < 2 &amp;", "d"]
        );
        assert_eq!(paragraphs("a < b <"), ["a < b <"]);
        assert_eq!(paragraphs("x <a href=unclosed"), ["x <a href=unclosed"]);
        assert_eq!(paragraphs("<!-- open <p>kept"), ["kept"]);
    }

    #[test]
    fn keeps_cells_apart() {
        assert_eq!(
            paragraphs("<tr><th>a</th><th>b</th><td>c</td><td>d</td></tr><x-y>e</x-y>f"),
            ["a", "b", "c", "d", "e", "f"]
        );
    }

    #[test]
    fn keeps_addresses_and_alternative_text() {
        assert_eq!(
            paragraphs(
                "<p>see <a class='x' href=\"a.html?b&amp;c\">this <i>page</i></a>, \
                 <img data-alt=\"no\" alt = 'a > b' src=pic.png>end <a href=x>open"
            ),
            ["see this page a.html?b&c , a > b pic.png end open x"]
        );
        assert_eq!(paragraphs("<a title=\"open>text</a>"), ["text"]);
        let data = "<img alt=me src=\"data:image/png;base64,AAAA\"><a href=' DATA:x'>y</a>";
        assert_eq!(paragraphs(data), ["me y"]);
    }

    #[test]
    fn an_image_without_src_has_the_address_of_its_largest_picture() {
        for (html, expected) in [
            ("<img alt=me srcset='s.png 1w, l.png 2w'>", "me l.png"),
            ("<img src=a.png srcset='s.png 1w, l.png 2w'>", "a.png"),
            ("<img srcset='data:image/png;base64,AA 2x'>x", "x"),
        ] {
            assert_eq!(paragraphs(html).join(" "), expected, "{html}");
        }
    }

    #[test]
    fn a_stray_quote_hides_nothing() {
        for (html, expected) in [
            ("<p x'>one</p><p>two</p><p y'>three</p>", "one two three"),
            ("<p>one</p><!don't><p>two</p><p>it's</p>", "one two it's"),
            (
                "<p>one</p don't=\"><p>two</p><p a=\"b\">three</p>",
                "one two three",
            ),
            ("<p \"a>b\">one</p>", "b\">one"),
            ("<title>no</title><p>one</p><title>two</title>", "one two"),
            ("<p>a <b c</p>", "a <b c"),
            ("<p>a <? b ?> c </ d></p>", "a <? b ?> c </ d>"),
        ] {
            assert_eq!(paragraphs(html).join(" "), expected, "{html}");
        }
    }
}
