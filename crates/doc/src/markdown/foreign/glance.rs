//! What a text says about itself, without making anything of it.

use pulldown_cmark::{Event, HeadingLevel, LinkType, Parser, Tag, TagEnd, TextMergeStream};

use super::html::without_comments;
use super::{Address, Changes, Dialect, comments};

/// What a text says about itself. Whether it is one of Obsidian nobody knows yet: its links by name and its tags are there in
/// any case.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Glance {
    /// A heading of the first level that the text begins with.
    pub heading: Option<String>,
    /// The `#tags` in it, without the sign. Each as often as it is there.
    pub tags: Vec<String>,
    /// What its links name in the way of Markdown.
    relative: Vec<String>,
    /// And in double brackets.
    named: Vec<String>,
}

impl Glance {
    /// What the links of the text name, but for the web.
    pub fn addresses(&self) -> impl Iterator<Item = Address<'_>> {
        let relative = self.relative.iter().map(|it| Address::Relative(it));
        relative.chain(self.named.iter().map(|it| Address::Name(it)))
    }
}

/// Looks through a text.
#[must_use]
pub fn glance(markdown: &str) -> Glance {
    let markdown = comments::without(markdown, &mut Changes::default());
    let events = Parser::new_ext(&markdown, Dialect::Obsidian.options());
    let mut look = Look::default();
    for event in TextMergeStream::new(events) {
        look.at(event);
    }
    let heading = look.found.heading.map(|it| it.trim().to_owned());
    Glance {
        heading: heading.filter(|it| !it.is_empty()),
        ..look.found
    }
}

/// What was found so far, and what is open.
#[derive(Default)]
struct Look {
    found: Glance,
    heading: Option<String>,
    /// Whether there is something that a reader sees, and what HTML there was before that.
    has_begun: bool,
    html: String,
    is_code: bool,
    links: usize,
}

impl Look {
    fn at(&mut self, event: Event<'_>) {
        match event {
            Event::Start(tag) => self.begin(tag),
            Event::End(TagEnd::Link | TagEnd::Image) => self.links = self.links.saturating_sub(1),
            Event::End(TagEnd::CodeBlock) => self.is_code = false,
            Event::Html(html) if !self.has_begun => self.html.push_str(&html),
            Event::End(TagEnd::HtmlBlock) => {
                let html = std::mem::take(&mut self.html);
                self.has_begun |= !without_comments(&html, &mut Changes::default())
                    .trim()
                    .is_empty();
            }
            Event::End(TagEnd::Heading(_)) => {
                let heading = self.heading.take();
                self.found.heading = self.found.heading.take().or(heading);
            }
            Event::Text(text) => {
                self.words(&text);
                if !self.is_code && self.links == 0 {
                    self.found.tags.extend(tags(&text).map(str::to_owned));
                }
            }
            Event::Code(text) => self.words(&text),
            Event::SoftBreak | Event::HardBreak => self.words(" "),
            Event::Rule => self.has_begun = true,
            Event::End(_)
            | Event::InlineMath(_)
            | Event::DisplayMath(_)
            | Event::Html(_)
            | Event::InlineHtml(_)
            | Event::FootnoteReference(_)
            | Event::TaskListMarker(_) => {}
        }
    }

    fn begin(&mut self, tag: Tag<'_>) {
        if let Tag::Link {
            link_type,
            dest_url,
            ..
        }
        | Tag::Image {
            link_type,
            dest_url,
            ..
        } = &tag
        {
            self.links += 1;
            self.found.name(*link_type, dest_url);
        }
        self.is_code |= matches!(tag, Tag::CodeBlock(_));
        let is_heading = matches!(
            tag,
            Tag::Heading {
                level: HeadingLevel::H1,
                ..
            }
        );
        if is_heading && !self.has_begun {
            self.heading = Some(String::new());
        }
        self.has_begun |= !matches!(tag, Tag::HtmlBlock);
    }

    fn words(&mut self, words: &str) {
        if let Some(heading) = &mut self.heading {
            heading.push_str(words);
        }
    }
}

impl Glance {
    fn name(&mut self, link: LinkType, address: &str) {
        let (address, _part) = split_part(address);
        if address.is_empty() {
            return;
        }
        if matches!(link, LinkType::WikiLink { .. }) {
            self.named.push(address.to_owned());
        } else if !has_scheme(address) {
            self.relative.push(address.to_owned());
        }
    }
}

/// An address, and what stands behind its `#`. A link in a table has a backslash before its bar.
pub(super) fn split_part(address: &str) -> (&str, &str) {
    let address = address.strip_suffix('\\').unwrap_or(address);
    let (address, part) = address.split_once('#').unwrap_or((address, ""));
    (address.trim(), part.trim())
}

/// Whether an address says by itself how to get there, such as `https:`, and is no way to a file.
pub(super) fn has_scheme(address: &str) -> bool {
    let is_scheme = |scheme: &str| {
        scheme.len() > 1
            && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
    };
    address.starts_with("//")
        || address
            .split_once(':')
            .is_some_and(|(scheme, _)| is_scheme(scheme))
}

/// The tags in some text: a `#` at the beginning of a word and what can be in a name, which is not only digits.
fn tags(text: &str) -> impl Iterator<Item = &str> {
    text.match_indices('#').filter_map(|(at, _)| {
        let (before, tag) = text.split_at(at);
        if !(before.is_empty() || before.ends_with(char::is_whitespace)) {
            return None;
        }
        let tag = tag.get(1..)?;
        let is_part = |c: char| {
            c.is_alphanumeric()
                || "_-/".contains(c)
                || !c.is_ascii() && !c.is_whitespace() && !is_mark(c)
        };
        let tag = tag.get(..tag.find(|c| !is_part(c)).unwrap_or(tag.len()))?;
        let tag = tag.trim_matches('/');
        tag.contains(|c: char| !c.is_ascii_digit()).then_some(tag)
    })
}

/// Signs beyond ASCII that end a sentence or a quotation, and no emoji.
fn is_mark(c: char) -> bool {
    matches!(c, '\u{2010}'..='\u{205e}' | '\u{3000}'..='\u{303f}' | '\u{ff01}'..='\u{ff0f}' | '«' | '»' | '¿' | '¡')
}
