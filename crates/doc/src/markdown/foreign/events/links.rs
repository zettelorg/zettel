//! The links of a text from elsewhere, and what it shows from other files.

use pulldown_cmark::{CowStr, Event, LinkType, Tag, TagEnd};
use zettel_api::{LinkHref, LinkTarget};

use super::super::super::SEPARATOR;
use super::super::super::formula::without_code;
use super::super::super::inline::{OpenLink, Piece};
use super::super::super::parse::Step;
use super::super::glance::{has_scheme, split_part};
use super::super::html::{self, only_pictures, without_comments};
use super::super::{Address, Changed, Leads, picture_width};
use super::{At, Reader, text};

/// The most of an odd address that is shown behind its text, in characters.
const MOST_OF_ADDRESS: usize = 2_000;

/// A picture that a page can show.
pub(super) struct Shown {
    link: LinkHref,
    alt: String,
    width: Option<u32>,
}

/// The words of a link, and what is in them that is no text.
#[derive(Default)]
pub(super) struct Words<'a> {
    steps: Vec<Step<'a>>,
    pub(super) plain: String,
    pub(super) pictures: Vec<Named>,
}

/// Something that a text shows from elsewhere.
pub(super) struct Named {
    address: String,
    is_name: bool,
    alt: String,
    width: Option<u32>,
}

/// Where a link leads.
enum Way {
    Web(LinkHref),
    To(Leads),
    /// Within the text itself, or nowhere.
    Here,
    /// Its address is one that nobody can follow from here.
    Odd,
}

/// The first characters of a text.
fn shortened(text: &str) -> String {
    let mut short: String = text.chars().take(MOST_OF_ADDRESS).collect();
    if short.len() < text.len() {
        short.push('…');
    }
    short
}

impl<'a, I: Iterator<Item = (Event<'a>, At)>> Reader<'a, '_, I> {
    pub(super) fn html_picture(&mut self, picture: html::Picture) {
        let named = Named {
            address: picture.address,
            is_name: false,
            alt: picture.alt,
            width: picture.width,
        };
        let Some(address) = picture.link else {
            return self.shown(&named);
        };
        let words = Words {
            pictures: vec![named],
            ..Words::default()
        };
        self.link((LinkType::Inline, &address, "".into()), words);
    }

    /// Everything until the end of the link or the picture that has begun.
    pub(super) fn words(&mut self) -> Words<'a> {
        let mut words = Words::default();
        let mut taken = 0;
        // The addresses of the pictures in it that are open.
        let mut open: Vec<Option<(LinkType, CowStr<'a>, usize)>> = Vec::new();
        for (event, at) in self.events.by_ref() {
            match event {
                Event::End(TagEnd::Link | TagEnd::Image) => match open.pop() {
                    None => break,
                    Some(None) => {}
                    Some(Some((link, address, from))) => {
                        // Of pictures in each other every word belongs to one: there can be a million of them.
                        let alt = words.plain.get(from.max(taken)..).unwrap_or_default();
                        let alt = alt.to_owned();
                        taken = words.plain.len();
                        words.pictures.push(named(link, &address, alt));
                    }
                },
                Event::Start(Tag::Image {
                    link_type,
                    dest_url,
                    ..
                }) => {
                    open.push(Some((link_type, dest_url, words.plain.len())));
                }
                Event::Start(Tag::Link { .. }) => open.push(None),
                Event::Text(text) => {
                    words.plain.push_str(&text);
                    words.steps.push(Step::Piece(Piece::Text(text)));
                }
                Event::Code(code) => {
                    words.plain.push_str(&code);
                    words.steps.push(Step::Piece(Piece::Code(code)));
                }
                Event::InlineMath(formula) | Event::DisplayMath(formula) => {
                    let formula = without_code(formula);
                    words.plain.push_str(&formula);
                    words.steps.push(Step::Piece(Piece::Formula(formula)));
                }
                Event::SoftBreak | Event::HardBreak => {
                    words.plain.push(' ');
                    words.steps.push(text(" "));
                }
                Event::InlineHtml(html) => {
                    let kept = without_comments(&html, self.changed);
                    let inner = only_pictures(&kept).unwrap_or_default();
                    self.changed.count(Changed::PictureVersion, inner.versions);
                    let inner = inner.all.into_iter();
                    let before = words.pictures.len();
                    words.pictures.extend(inner.map(|picture| Named {
                        address: picture.address,
                        is_name: false,
                        alt: picture.alt,
                        width: picture.width,
                    }));
                    if words.pictures.len() == before && !kept.is_empty() {
                        words.plain.push_str(&kept);
                        words.steps.push(Step::Piece(Piece::Html(kept.into())));
                    }
                }
                event @ (Event::Start(_)
                | Event::End(_)
                | Event::Html(_)
                | Event::FootnoteReference(_)
                | Event::Rule
                | Event::TaskListMarker(_)) => words.steps.push(Step::Event(event, at)),
            }
        }
        words
    }

    fn way(&mut self, address: &str, is_name: bool) -> Way {
        // Without an address it is a link that nobody has finished. As a way to a file it would be the folder.
        if address.is_empty() {
            return Way::Here;
        }
        if is_name {
            return Way::To(self.around.leads(Address::Name(address)));
        }
        if address.starts_with("data:") {
            return Way::To(self.around.leads(Address::Embedded(address)));
        }
        if has_scheme(address) && !self.around.has_on_the_web(address) {
            let web = LinkHref::parse(address).ok();
            let web = web.filter(|href| matches!(href.target(), LinkTarget::Web(_)));
            return web.map_or(Way::Odd, Way::Web);
        }
        Way::To(self.around.leads(Address::Relative(address)))
    }

    pub(super) fn link(
        &mut self,
        (link, whole, title): (LinkType, &str, CowStr<'a>),
        mut words: Words<'a>,
    ) {
        let is_name = matches!(link, LinkType::WikiLink { .. });
        let has_words = !matches!(link, LinkType::WikiLink { has_pothole: false });
        let pictures = std::mem::take(&mut words.pictures);
        if words.plain.trim().is_empty() {
            // A picture that leads somewhere is a picture, and its words lead there.
            let alt = pictures
                .iter()
                .map(|it| it.alt.trim())
                .find(|alt| !alt.is_empty());
            words.steps = alt.map(|alt| text(alt.to_owned())).into_iter().collect();
            words.plain = alt.unwrap_or_default().to_owned();
        }
        let (address, part) = split_part(whole);
        let whole_or = |is_web: bool| if is_web { whole } else { address };
        let is_web = !is_name && has_scheme(address);
        if !has_words {
            words.plain = shown_name(address, part);
            words.steps = vec![text(words.plain.clone())];
        }
        let way = self.way(whole_or(is_web), is_name);
        if !part.is_empty() && !is_web {
            self.count(Changed::Anchor);
        }
        // Without words of its own it shows the title of the page, whatever that will be.
        let is_own = has_words && !words.plain.trim().is_empty() || !part.is_empty();
        self.leading(way, words, (whole, is_own, title));
        for picture in &pictures {
            self.push(text(" "));
            self.shown(picture);
        }
    }

    fn leading(
        &mut self,
        way: Way,
        words: Words<'a>,
        (address, is_own, title): (&str, bool, CowStr<'a>),
    ) {
        let href = match way {
            Way::Web(href) => {
                let (link_type, id) = (LinkType::Inline, "".into());
                let dest_url = href.as_str().to_owned().into();
                self.event(Event::Start(Tag::Link {
                    link_type,
                    dest_url,
                    title,
                    id,
                }));
                // A link without words is none that anybody could see.
                if words.plain.trim().is_empty() {
                    self.push(text(shortened(href.as_str())));
                }
                words.steps.into_iter().for_each(|step| self.push(step));
                self.event(Event::End(TagEnd::Link));
                return;
            }
            Way::Here => return words.steps.into_iter().for_each(|step| self.push(step)),
            Way::To(Leads::Nowhere) => return self.words_and_address(words, address),
            Way::Odd => {
                self.changed.tell(Changed::AddressAsText, address);
                return self.words_and_address(words, address);
            }
            Way::To(Leads::Page { page, title }) => {
                let href = LinkHref::page(page);
                if !is_own || words.plain.trim() == title.trim() {
                    self.push(Step::Piece(Piece::OpenLink(OpenLink::to(&href))));
                    self.push(Step::Piece(Piece::CloseLink));
                    return;
                }
                href
            }
            Way::To(Leads::File { file, name } | Leads::Picture { file, name }) => {
                let href = LinkHref::file(file);
                if !is_own {
                    self.push(Step::Piece(Piece::OpenLink(OpenLink::to(&href))));
                    self.push(text(name));
                    self.push(Step::Piece(Piece::CloseLink));
                    return;
                }
                href
            }
        };
        self.push(Step::Piece(Piece::OpenLink(OpenLink::to(&href))));
        words.steps.into_iter().for_each(|step| self.push(step));
        // They are the author's own, whatever they say.
        self.push(Step::Piece(Piece::Html(SEPARATOR.into())));
        self.push(Step::Piece(Piece::CloseLink));
    }

    /// The words of a link that leads nowhere, with its address behind them if they do not say it.
    fn words_and_address(&mut self, words: Words<'a>, address: &str) {
        let is_said = words.plain.trim() == address.trim() || address.starts_with("data:");
        let has_words = !words.steps.is_empty();
        words.steps.into_iter().for_each(|step| self.push(step));
        let address = shortened(address);
        if !has_words {
            self.push(text(address));
        } else if !is_said {
            self.push(text(format!(" ({address})")));
        }
    }

    /// A picture, or whatever else a text shows from elsewhere.
    pub(super) fn shown(&mut self, shown: &Named) {
        let (address, part) = split_part(&shown.address);
        let is_web = !shown.is_name && has_scheme(address);
        let whole = if is_web {
            shown.address.as_str()
        } else {
            address
        };
        let words = |plain: &str| Words {
            steps: vec![text(plain.to_owned())],
            plain: plain.to_owned(),
            pictures: Vec::new(),
        };
        let alt = shown.alt.trim();
        let said = match alt.is_empty() {
            true if whole.starts_with("data:") => words("Picture"),
            true => words(&shown_name(whole, part)),
            false => words(alt),
        };
        let way = self.way(whole, shown.is_name);
        if let Way::To(Leads::Picture { file, name }) = &way {
            self.picture(Shown {
                link: LinkHref::file(*file),
                alt: if alt.is_empty() && shown.is_name {
                    name.clone()
                } else {
                    alt.to_owned()
                },
                width: shown.width,
            });
            return;
        }
        match &way {
            Way::Web(_) => self.count(Changed::RemotePictureAsLink),
            Way::To(Leads::Page { .. }) => self.count(Changed::EmbedAsLink),
            Way::Here | Way::Odd | Way::To(_) => {}
        }
        if !part.is_empty() && !is_web {
            self.count(Changed::Anchor);
        }
        let is_own = !alt.is_empty() || !part.is_empty();
        self.leading(way, said, (whole, is_own, "".into()));
    }

    fn picture(&mut self, picture: Shown) {
        if self.fixed > 0 {
            self.count(Changed::PictureMoved);
            self.pictures.push(picture);
        } else if self.styles > 0 {
            self.count(Changed::PictureAsLink);
            let words = if picture.alt.is_empty() {
                "Picture".to_owned()
            } else {
                picture.alt
            };
            self.push(Step::Piece(Piece::OpenLink(OpenLink::to(&picture.link))));
            self.push(text(words));
            self.push(Step::Piece(Piece::CloseLink));
        } else {
            self.event(Event::End(TagEnd::Paragraph));
            self.picture_block(picture);
            self.event(Event::Start(Tag::Paragraph));
            self.after_picture = true;
        }
    }

    pub(super) fn picture_block(&mut self, picture: Shown) {
        self.event(Event::Start(Tag::Paragraph));
        let link = OpenLink::to(&picture.link).into_picture(picture.width.map(picture_width));
        self.push(Step::Piece(Piece::OpenLink(link)));
        if !picture.alt.is_empty() {
            self.push(text(picture.alt));
        }
        self.push(Step::Piece(Piece::CloseLink));
        self.event(Event::End(TagEnd::Paragraph));
    }
}

/// What a link in double brackets shows that has no words of its own.
fn shown_name(address: &str, part: &str) -> String {
    let part = part.trim_start_matches('^').replace('#', " > ");
    match (address.is_empty(), part.is_empty()) {
        (true, _) => part,
        (false, true) => address.to_owned(),
        (false, false) => format!("{address} > {part}"),
    }
}

/// Takes the width of a picture off its words: `![map|300](…)`, `![[map.png|300x200]]`.
pub(super) fn named(link: LinkType, address: &str, words: String) -> Named {
    let is_name = matches!(link, LinkType::WikiLink { .. });
    let has_words = !matches!(link, LinkType::WikiLink { has_pothole: false });
    let words = if has_words { words } else { String::new() };
    let (alt, last) = words.rsplit_once('|').unwrap_or(("", &words));
    let size = last.split('x').next().unwrap_or(last).trim();
    let width: Option<u32> = size.parse().ok().filter(|width| *width > 0);
    let is_size = width.is_some() && (is_name || words.contains('|'));
    Named {
        address: address.to_owned(),
        is_name,
        alt: if is_size { alt.to_owned() } else { words },
        width: width.filter(|_| is_size),
    }
}
