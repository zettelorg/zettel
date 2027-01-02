//! Reads a line of text with its marks.

mod elsewhere;

use pulldown_cmark::{CowStr, Event, LinkType, Tag, TagEnd};
use serde::Deserialize as _;
use serde::de::IntoDeserializer as _;
use serde::de::value::{Error as ValueError, StrDeserializer};
use zettel_api::{
    FileId, ImageWidth, Inline, LinkHref, LinkTarget, Mark, MarkdownLoss, PageId, UserId, ViewId,
};

use super::formula::formulas;
use super::{Losses, Names, OtherWords, Reading, SEPARATOR, USER, shown};
use crate::blocks::{Line, ShownAs, single_line};

/// The most bytes of addresses in the text of one page. A long address on every other word of a
/// long text would take thousands of times the memory of its Markdown, and no document could hold
/// it. Links past this are lost.
const MAX_ADDRESS_BYTES: usize = 32 << 20;

/// A piece of a line, as the parser finds it.
#[derive(Debug)]
pub(super) enum Piece<'a> {
    Text(CowStr<'a>),
    Code(CowStr<'a>),
    /// The source of a formula.
    Formula(CowStr<'a>),
    Html(CowStr<'a>),
    LineBreak,
    Begin(Style),
    End(Style),
    OpenLink(OpenLink<'a>),
    CloseLink,
}

#[derive(Debug, Clone, Copy)]
pub(super) enum Style {
    Bold,
    Italic,
    Strike,
}

#[derive(Debug)]
pub(super) struct OpenLink<'a> {
    is_image: bool,
    address: CowStr<'a>,
    title: Title,
    /// Only a text from elsewhere says it.
    width: Option<ImageWidth>,
}

/// What stands behind the address of a link, in quotes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Title {
    None,
    /// One of our words: the link is shown as this, if its paragraph is nothing else.
    Shows(ShownAs),
    /// The link is the rows of the database that it leads to, in this view, if its paragraph is nothing else.
    Database(Option<ViewId>),
    /// What a link shows when the pointer is over it. No link of a page has that.
    Other,
}

impl Title {
    fn of(title: &str) -> Self {
        if let Some(shown) = shown::read(title) {
            return Self::Shows(shown);
        }
        match shown::read_database(title) {
            Some(shown) => Self::Database(shown.view_id),
            None if title.is_empty() => Self::None,
            None => Self::Other,
        }
    }
}

impl<'a> Piece<'a> {
    /// The event back if it is not part of a line.
    pub(super) fn of(event: Event<'a>) -> Result<Self, Event<'a>> {
        Ok(match event {
            Event::Text(text) | Event::FootnoteReference(text) => Self::Text(text),
            Event::InlineMath(formula) | Event::DisplayMath(formula) => Self::Formula(formula),
            Event::Code(text) => Self::Code(text),
            Event::InlineHtml(html) => Self::Html(html),
            Event::SoftBreak => Self::Text(CowStr::Borrowed(" ")),
            Event::HardBreak => Self::LineBreak,
            Event::Start(Tag::Strong) => Self::Begin(Style::Bold),
            Event::Start(Tag::Emphasis) => Self::Begin(Style::Italic),
            Event::Start(Tag::Strikethrough) => Self::Begin(Style::Strike),
            Event::End(TagEnd::Strong) => Self::End(Style::Bold),
            Event::End(TagEnd::Emphasis) => Self::End(Style::Italic),
            Event::End(TagEnd::Strikethrough) => Self::End(Style::Strike),
            Event::Start(Tag::Link {
                link_type,
                dest_url,
                title,
                ..
            }) => Self::OpenLink(OpenLink {
                is_image: false,
                address: match link_type == LinkType::Email {
                    true => format!("mailto:{dest_url}").into(),
                    false => dest_url,
                },
                title: Title::of(&title),
                width: None,
            }),
            Event::Start(Tag::Image {
                dest_url, title, ..
            }) => Self::OpenLink(OpenLink {
                is_image: true,
                address: dest_url,
                title: Title::of(&title),
                width: None,
            }),
            Event::End(TagEnd::Link | TagEnd::Image) => Self::CloseLink,
            Event::Start(_)
            | Event::End(_)
            | Event::Html(_)
            | Event::Rule
            | Event::TaskListMarker(_) => return Err(event),
        })
    }
}

/// What is kept from line to line.
#[derive(Debug)]
pub(super) struct State<'n> {
    names: &'n Names,
    reading: &'n Reading,
    pub(super) lost: Losses,
    /// The first link of which it is not clear whether its words are a name.
    pub(super) unclear: Option<OtherWords>,
    address_bytes: usize,
}

impl<'n> State<'n> {
    pub(super) fn new(names: &'n Names, reading: &'n Reading) -> Self {
        Self {
            names,
            reading,
            lost: Losses::new(),
            unclear: None,
            address_bytes: 0,
        }
    }

    /// Finds out whether the text of a link is the author's own: it is, unless it is today's name of what the link leads
    /// to. If the text around it names that already, it can be an older name, and is noted.
    fn find_words(&mut self, link: &mut Link, text: &[Inline]) {
        if link.has_own_text || is_name(&link.target, text, self.names) {
            return;
        }
        link.has_own_text = true;
        let named = link.target.named().filter(|_| !link.is_image);
        if let Some(named) = named.filter(|named| self.reading.names(named)) {
            let words = || OtherWords::new(named, &plain(text), self.names);
            self.unclear.get_or_insert_with(words);
        }
    }
}

#[derive(Debug)]
pub(super) struct ReadLine {
    pub(super) text: Vec<Inline>,
    /// The block that the line stands for if it has a paragraph of its own.
    pub(super) alone: Option<Alone>,
    /// As what the word behind the address of its links says that the line is shown.
    pub(super) shows: Option<ShownAs>,
}

/// A link or an image that is the whole line.
#[derive(Debug)]
pub(super) enum Alone {
    Image {
        file_id: Option<FileId>,
        alt: String,
        width: Option<ImageWidth>,
    },
    File {
        file_id: Option<FileId>,
        name: String,
    },
    PageLink(PageId),
    Database {
        page_id: PageId,
        view_id: Option<ViewId>,
    },
}

pub(super) fn read_line(pieces: Vec<Piece<'_>>, state: &mut State<'_>) -> ReadLine {
    let mut reader = Reader {
        line: Line::default(),
        open: Open::default(),
        link: None,
        alone: None,
        shows: None,
        state,
    };
    // A comment has none: whoever changes one could not write it.
    let pieces = match reader.state.reading {
        Reading::Page => formulas(pieces),
        Reading::Remark { .. } => pieces,
    };
    let underlines = underlines(&pieces);
    let last = pieces.len().saturating_sub(1);
    for (index, piece) in pieces.into_iter().enumerate() {
        match underlines.get(index).copied().flatten() {
            Some(Edge::Begin) => reader.open.underline += 1,
            Some(Edge::End) => close(&mut reader.open.underline),
            None => reader.piece(piece, index == 0, index == last),
        }
    }
    let mut text = reader.line.finish();
    // The last of them only shows that there is a line.
    if text.iter().all(|inline| *inline == Inline::LineBreak) {
        text.pop();
    }
    ReadLine {
        text,
        alone: reader.alone,
        shows: reader.shows,
    }
}

#[derive(Debug, Clone, Copy)]
enum Edge {
    Begin,
    End,
}

/// Which pieces are a `<u>` and a `</u>` that belong together. Any other is text, like all HTML.
fn underlines(pieces: &[Piece<'_>]) -> Vec<Option<Edge>> {
    let mut edges = vec![None; pieces.len()];
    let mut open = Vec::new();
    for (index, piece) in pieces.iter().enumerate() {
        let Piece::Html(html) = piece else {
            continue;
        };
        if html.eq_ignore_ascii_case("<u>") {
            open.push(index);
        } else if html.eq_ignore_ascii_case("</u>")
            && let Some(begin) = open.pop()
        {
            edges[begin] = Some(Edge::Begin);
            edges[index] = Some(Edge::End);
        }
    }
    edges
}

pub(super) fn is_break(html: &str) -> bool {
    ["<br>", "<br/>", "<br />"]
        .iter()
        .any(|tag| html.eq_ignore_ascii_case(tag))
}

/// How many of each mark are open: one can be inside another of its kind.
#[derive(Debug, Default)]
struct Open {
    bold: u32,
    italic: u32,
    underline: u32,
    strike: u32,
}

impl Open {
    fn style(&mut self, style: Style) -> &mut u32 {
        match style {
            Style::Bold => &mut self.bold,
            Style::Italic => &mut self.italic,
            Style::Strike => &mut self.strike,
        }
    }
}

fn close(count: &mut u32) {
    *count = count.saturating_sub(1);
}

/// A link or an image whose text is being read.
struct Link {
    is_image: bool,
    is_first: bool,
    target: Target,
    text: Line,
    /// Whether its text is the author's own, whatever it says.
    has_own_text: bool,
    /// How many links and images are open inside.
    inside: usize,
    title: Title,
    width: Option<ImageWidth>,
}

enum Target {
    Href(LinkHref),
    Person(UserId),
    /// No address at all: a file that is lost.
    Nowhere,
    /// An address that no link can have, as far as it can be shown.
    Refused(String),
}

impl Target {
    fn of(address: &str) -> Self {
        if address.is_empty() {
            return Self::Nowhere;
        }
        if let Some(id) = address.strip_prefix(USER) {
            let id: StrDeserializer<'_, ValueError> = id.into_deserializer();
            if let Ok(id) = UserId::deserialize(id) {
                return Self::Person(id);
            }
        }
        match LinkHref::parse(address) {
            Ok(href) => Self::Href(href),
            // A picture written into its address, for example.
            Err(_) if address.len() > LinkHref::MAX_CHARS => Self::Refused(String::new()),
            Err(_) => Self::Refused(address.to_owned()),
        }
    }

    fn href(&self) -> Option<&LinkHref> {
        match self {
            Self::Href(href) => Some(href),
            Self::Person(_) | Self::Nowhere | Self::Refused(_) => None,
        }
    }

    fn page(&self) -> Option<PageId> {
        match self.href()?.target() {
            LinkTarget::Page(id) => Some(id),
            LinkTarget::File(_) | LinkTarget::Web(_) => None,
        }
    }

    /// The page or the person that it leads to, as a text names it.
    fn named(&self) -> Option<Inline> {
        match self {
            Self::Person(user_id) => Some(Inline::Mention {
                id: None,
                user_id: *user_id,
            }),
            Self::Href(_) | Self::Nowhere | Self::Refused(_) => {
                self.page().map(|page_id| Inline::PageLink { page_id })
            }
        }
    }

    /// The address to show for a link without text.
    fn address(&self) -> &str {
        match self {
            Self::Href(href) => href.as_str(),
            Self::Refused(address) => address,
            Self::Person(_) | Self::Nowhere => "",
        }
    }
}

struct Reader<'s, 'n> {
    line: Line,
    open: Open,
    link: Option<Link>,
    alone: Option<Alone>,
    /// What the first link with such a title says.
    shows: Option<ShownAs>,
    state: &'s mut State<'n>,
}

impl Reader<'_, '_> {
    fn piece(&mut self, piece: Piece<'_>, is_first: bool, is_last: bool) {
        match piece {
            Piece::Text(text) => self.text(&text, None),
            Piece::Code(code) => self.text(&code, Some(Mark::Code)),
            Piece::Formula(formula) => self.text(&formula, Some(Mark::Math)),
            Piece::Html(html) if is_break(&html) => self.current().push(Inline::LineBreak),
            Piece::Html(html) if *html == *SEPARATOR => {
                if let Some(link) = &mut self.link {
                    link.has_own_text = true;
                }
            }
            Piece::Html(html) => self.text(&html, None),
            Piece::LineBreak => self.current().push(Inline::LineBreak),
            Piece::Begin(style) => *self.open.style(style) += 1,
            Piece::End(style) => close(self.open.style(style)),
            Piece::OpenLink(link) => self.open_link(&link, is_first),
            Piece::CloseLink => self.close_link(is_last),
        }
    }

    /// Where text goes.
    fn current(&mut self) -> &mut Line {
        match &mut self.link {
            Some(link) => &mut link.text,
            None => &mut self.line,
        }
    }

    /// `own` is the mark of the piece itself.
    fn text(&mut self, text: &str, own: Option<Mark>) {
        let marks = self.marks(own);
        self.current().push_text(text, &marks);
    }

    fn marks(&mut self, own: Option<Mark>) -> Vec<Mark> {
        let open = &self.open;
        let marks = [
            (open.bold > 0, Mark::Bold),
            (open.italic > 0, Mark::Italic),
            (open.underline > 0, Mark::Underline),
            (open.strike > 0, Mark::Strike),
        ];
        let marks = marks.into_iter().filter(|(is_open, _)| *is_open);
        let mut marks: Vec<_> = marks.map(|(_, mark)| mark).chain(own).collect();
        if let Some(href) = self.link.as_ref().and_then(|link| link.target.href()) {
            let bytes = self.state.address_bytes + href.as_str().len();
            if bytes > MAX_ADDRESS_BYTES {
                self.state.lost.insert(MarkdownLoss::Address);
            } else {
                self.state.address_bytes = bytes;
                marks.push(Mark::Link { href: href.clone() });
            }
        }
        marks
    }

    fn open_link(&mut self, link: &OpenLink<'_>, is_first: bool) {
        // Inside another link no title says anything.
        let is_lost = match link.title {
            Title::None => false,
            Title::Shows(_) | Title::Database(_) => self.link.is_some(),
            Title::Other => true,
        };
        if is_lost {
            self.state.lost.insert(MarkdownLoss::LinkTitle);
        }
        // Of an image inside a link only the outer one can be kept, and the text of both.
        if let Some(outer) = &mut self.link {
            outer.inside += 1;
            self.state.lost.insert(match link.is_image {
                true => MarkdownLoss::Image,
                false => MarkdownLoss::Address,
            });
            return;
        }
        self.link = Some(Link {
            is_image: link.is_image,
            is_first,
            target: Target::of(&link.address),
            text: Line::default(),
            has_own_text: false,
            inside: 0,
            title: link.title,
            width: link.width,
        });
    }

    /// What one of our words behind the address says of the line. Where it says nothing, it is lost.
    fn read_title(&mut self, link: &Link) {
        let is_kept = match link.title {
            Title::None | Title::Other => return,
            // It is about a link to another site. A second link says the same or nothing.
            Title::Shows(shown) => {
                let is_web = link.target.href().is_some_and(|href| href.web().is_some());
                is_web && !link.is_image && *self.shows.get_or_insert(shown) == shown
            }
            Title::Database(_) => matches!(self.alone, Some(Alone::Database { .. })),
        };
        if !is_kept {
            self.state.lost.insert(MarkdownLoss::LinkTitle);
        }
    }

    fn close_link(&mut self, is_last: bool) {
        if let Some(outer) = self.link.as_mut().filter(|link| link.inside > 0) {
            outer.inside -= 1;
            return;
        }
        let Some(mut link) = self.link.take() else {
            return;
        };
        let text = std::mem::take(&mut link.text).finish();
        self.state.find_words(&mut link, &text);
        if link.is_first && is_last {
            let reading = self.state.reading;
            self.alone = alone(&link, &text).filter(|alone| reading.has_block(alone));
        }
        self.read_title(&link);
        if link.is_image && self.alone.is_none() {
            self.state.lost.insert(MarkdownLoss::Image);
        }
        if let Some(page_link) = page_link(&link) {
            self.line.push(page_link);
            return;
        }
        if let Target::Person(user_id) = link.target {
            let name = self.state.names.person(user_id);
            self.line.push(Inline::Mention { id: None, user_id });
            push_further_words(&mut self.line, text, name);
            return;
        }
        if matches!(link.target, Target::Refused(_)) {
            self.state.lost.insert(MarkdownLoss::Address);
        }
        if text.is_empty() {
            let address = link.target.address().to_owned();
            self.link = Some(link);
            let marks = self.marks(None);
            self.link = None;
            self.line.push_text(&address, &marks);
        }
        for inline in text {
            self.line.push(inline);
        }
    }
}

/// Whether the text of a link to a page or a person is what we would write there, or nothing.
fn is_name(target: &Target, text: &[Inline], names: &Names) -> bool {
    let text = plain(text);
    text.is_empty()
        || match target {
            Target::Person(id) => text.strip_prefix('@').unwrap_or(&text) == names.person(*id),
            Target::Href(_) | Target::Nowhere | Target::Refused(_) => {
                target.page().is_some_and(|id| names.page(id) == text)
            }
        }
}

/// The link that shows the title of the page, whatever that will be.
fn page_link(link: &Link) -> Option<Inline> {
    let page_id = link.target.page()?;
    (!link.is_image && !link.has_own_text).then_some(Inline::PageLink { page_id })
}

/// Adds what a mention says besides the name. A mention itself has no text.
fn push_further_words(line: &mut Line, text: Vec<Inline>, name: &str) {
    let all = plain(&text);
    let named = all.strip_prefix('@').unwrap_or(&all).strip_prefix(name);
    let rest = named.filter(|rest| !rest.starts_with(char::is_alphanumeric));
    let mut known = match rest {
        Some(rest) => all.chars().count() - rest.chars().count(),
        None => 0,
    };
    if known == 0 && !all.is_empty() {
        line.push_text(" ", &[]);
    }
    for inline in text {
        let Inline::Text { text, marks } = inline else {
            // Counted as a space.
            if known == 0 {
                line.push(inline);
            }
            known = known.saturating_sub(1);
            continue;
        };
        let rest = text.char_indices().nth(known).map(|(start, _)| start);
        line.push_text(rest.map_or("", |start| &text[start..]), &marks);
        known = known.saturating_sub(text.chars().count());
    }
}

fn alone(link: &Link, text: &[Inline]) -> Option<Alone> {
    let file_id = match &link.target {
        Target::Href(href) => match href.target() {
            LinkTarget::File(id) => Some(id),
            // Its words are the title of the database, whatever somebody has written there: the block has none.
            LinkTarget::Page(page_id)
                if !link.is_image
                    && let Title::Database(view_id) = link.title =>
            {
                return Some(Alone::Database { page_id, view_id });
            }
            LinkTarget::Page(id) if !link.is_image && !link.has_own_text => {
                return Some(Alone::PageLink(id));
            }
            LinkTarget::Page(_) | LinkTarget::Web(_) => return None,
        },
        Target::Nowhere => None,
        Target::Person(_) | Target::Refused(_) => return None,
    };
    let text = plain(text);
    Some(match link.is_image {
        true => Alone::Image {
            file_id,
            alt: text,
            width: link.width,
        },
        false => Alone::File {
            file_id,
            name: text,
        },
    })
}

fn plain(line: &[Inline]) -> String {
    let text = line.iter().map(|inline| match inline {
        Inline::Text { text, .. } => text.as_str(),
        Inline::LineBreak | Inline::Mention { .. } | Inline::PageLink { .. } => " ",
    });
    single_line(&text.collect::<String>())
}
