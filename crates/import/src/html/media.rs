//! Images and figures.

use super::Converter;
use super::dom::NodeId;
use super::line::{Flow, Style, join_lines, text_block};
use super::srcset;
use super::style::declarations;
use crate::document::{
    Block, EmbeddedImage, ImageAlign, ImageBlock, ImageSource, ImageWidth, Inline, TextKind,
};
use crate::links::{Address, Links, is_data};
use crate::report::UnresolvedReason;
use crate::text::shorten;
use crate::tree::{Note, NoteType};
use crate::warning::Warning;

/// How long an address is that has a picture of nothing in it, or one that is a blur.
const TINY_ADDRESS: usize = 2_048;

/// How many bytes a file of the export has that is such a picture.
const TINY_FILE: u64 = 200;

/// What pages call them.
const PLACEHOLDERS: [&str; 7] = [
    "1x1",
    "blank",
    "lazy",
    "pixel",
    "placeholder",
    "spacer",
    "transparent",
];

impl<'a> Converter<'a> {
    /// Every kind of image, wherever it is.
    pub(super) fn image(&mut self, id: NodeId, style: &Style, flow: &mut Flow) {
        if !self.is_image(id) {
            return;
        }
        let address = self.image_address(id);
        let alt = self.dom.attribute(id, "alt").unwrap_or_default();
        match image_source(self.links, address) {
            Found::Image(source) => flow.block(Block::Image(ImageBlock {
                source,
                alt: alt.to_owned(),
                caption: Vec::new(),
                width: width(self.dom.style(id)).or(style.figure_width),
                align: self.align(id).or(style.figure_align),
                link: style.link.clone(),
            })),
            // A picture of a drawing or diagram becomes a link to that note.
            Found::Note(note) => {
                let id = note.id.clone();
                self.warn(Warning::NoteImageAsLink { note: id });
                self.title_link(note, style, flow);
            }
            Found::Skipped(note) => {
                self.unresolved(address, &note.title, UnresolvedReason::TargetSkipped);
                self.missing_image(address);
                match alt.trim().is_empty() {
                    true => self.add_text(&note.title, None, style, flow),
                    false => flow.word(alt, style),
                }
            }
            Found::Nothing => {
                self.missing_image(address);
                flow.word(alt, style);
            }
        }
    }

    /// Whether there was ever anything to see: one without an address shows nothing, unless it says what it would show.
    pub(super) fn is_image(&self, id: NodeId) -> bool {
        let alt = self.dom.attribute(id, "alt").unwrap_or_default();
        !alt.trim().is_empty() || !self.image_address(id).trim().is_empty()
    }

    /// Where the image is: the first of these places that says anything, and is not only there until a script has loaded the
    /// image. Nothing that says so may be forgotten here, because an image without an address is none, and goes without a word.
    fn image_address(&self, id: NodeId) -> &'a str {
        let waits = self.late_addresses(id).next().is_some();
        let all = || self.addresses(id).chain(self.late_addresses(id));
        let real = all().find(|it| !self.is_placeholder(it, waits));
        real.or_else(|| all().next()).unwrap_or_default()
    }

    /// What an attribute says, if that is anything.
    fn said(&self, id: NodeId, name: &str) -> Option<&'a str> {
        let address = self.dom.attribute(id, name)?;
        (!address.trim().is_empty()).then_some(address)
    }

    fn largest(&self, id: NodeId, name: &str) -> Option<&'a str> {
        srcset::largest(self.said(id, name)?)
    }

    /// The `<source>` elements beside an image in a `<picture>`.
    fn sources(&self, id: NodeId) -> impl Iterator<Item = NodeId> {
        let dom = self.dom;
        let picture = dom.node(id).and_then(|node| node.parent);
        let picture = picture.filter(|parent| dom.tag(*parent) == "picture");
        let beside = picture
            .into_iter()
            .flat_map(move |picture| dom.children(picture));
        beside.filter(move |beside| dom.tag(*beside) == "source")
    }

    /// The addresses that a browser knows, the one that it takes first.
    fn addresses(&self, id: NodeId) -> impl Iterator<Item = &'a str> {
        let own = [self.said(id, "src"), self.largest(id, "srcset")];
        let beside = self
            .sources(id)
            .map(|source| self.largest(source, "srcset"));
        own.into_iter().chain(beside).flatten()
    }

    /// Those that a script takes when the image comes into view, and one in a place where nobody looks for it.
    fn late_addresses(&self, id: NodeId) -> impl Iterator<Item = &'a str> {
        let late = |id| [self.said(id, "data-src"), self.largest(id, "data-srcset")];
        let beside = self.sources(id).flat_map(move |source| {
            let [one, other] = late(source);
            [one, other, self.said(source, "src")]
        });
        late(id).into_iter().chain(beside).flatten()
    }

    /// Whether an address is that of a picture which only keeps the place of another one: it is tiny, or it is called so, or it is
    /// written into the page in a way that none can be read from.
    /// `waits` says whether the page loads the picture later: otherwise a small file is a small picture.
    fn is_placeholder(&self, address: &str, waits: bool) -> bool {
        if is_data(address) {
            return address.len() <= TINY_ADDRESS || EmbeddedImage::parse(address).is_err();
        }
        let path = address.split(['?', '#']).next().unwrap_or(address);
        let name = path.rsplit('/').next().unwrap_or(path);
        let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
        if PLACEHOLDERS
            .iter()
            .any(|known| stem.eq_ignore_ascii_case(known))
        {
            return true;
        }
        match self.links.resolve(address) {
            Address::File(file) => waits && self.links.size_of(&file.entry) <= Some(TINY_FILE),
            Address::Note { .. }
            | Address::SkippedNote(_)
            | Address::Elsewhere { .. }
            | Address::External(_)
            | Address::SamePage(_)
            | Address::MissingAttachment
            | Address::Unknown
            | Address::Unsafe => false,
        }
    }

    /// Its sources are other files of the image in it, so they are no loss. Without an image a browser shows nothing.
    pub(super) fn picture(&mut self, id: NodeId, style: &Style, flow: &mut Flow) {
        let dom = self.dom;
        let has_image = dom.children(id).any(|child| dom.tag(child) == "img");
        for child in dom.children(id) {
            if !has_image || dom.tag(child) != "source" {
                self.node(child, style, flow);
            }
        }
    }

    /// The side that an image or its figure says by its class. One that has text beside it in Trilium stands on
    /// that side here, without the text.
    fn align(&self, id: NodeId) -> Option<ImageAlign> {
        let is = |classes| self.dom.has_any_class(id, classes);
        if is(&["image-style-align-left", "image-style-block-align-left"]) {
            Some(ImageAlign::Left)
        } else if is(&["image-style-align-center"]) {
            Some(ImageAlign::Center)
        } else if is(&[
            "image-style-align-right",
            "image-style-block-align-right",
            "image-style-side",
        ]) {
            Some(ImageAlign::Right)
        } else {
            None
        }
    }

    fn missing_image(&mut self, address: &str) {
        self.warn(Warning::MissingImage {
            address: shorten(address),
        });
    }

    /// A figure is an image or a table with a caption. The caption moves into the block.
    pub(super) fn figure(&mut self, id: NodeId, style: &Style, flow: &mut Flow) {
        let dom = self.dom;
        let style = &Style {
            figure_width: width(dom.style(id)),
            figure_align: self.align(id),
            ..style.clone()
        };
        let mut content = Flow::default();
        let mut captions = Vec::new();
        for child in dom.children(id) {
            match dom.tag(child) {
                "figcaption" => captions.extend(self.blocks(child, style)),
                _ => self.node(child, style, &mut content),
            }
        }
        let mut blocks = self.finish(content);
        match join_lines(captions) {
            Ok(caption) => {
                if let Some(caption) = attach_caption(&mut blocks, caption) {
                    blocks.push(text_block(TextKind::Paragraph, caption, Vec::new()));
                }
            }
            Err(captions) => blocks.extend(captions),
        }
        flow.append(blocks);
    }
}

fn image_source<'a>(links: &'a Links<'a>, address: &str) -> Found<'a> {
    if is_data(address) {
        return EmbeddedImage::parse(address).map_or(Found::Nothing, |image| {
            Found::Image(ImageSource::Embedded(image))
        });
    }
    match links.resolve(address) {
        Address::File(file) => Found::Image(ImageSource::Archive(file)),
        Address::External(url) => Found::Image(ImageSource::Remote(url)),
        Address::Note { note, .. } if note.note_type == NoteType::Image => {
            links.note_file(note).map_or(Found::Nothing, |file| {
                Found::Image(ImageSource::Archive(file))
            })
        }
        Address::Note { note, .. } => Found::Note(note),
        Address::SkippedNote(note) => Found::Skipped(note),
        Address::SamePage(_)
        | Address::MissingAttachment
        | Address::Elsewhere { .. }
        | Address::Unknown
        | Address::Unsafe => Found::Nothing,
    }
}

/// What an image address leads to.
enum Found<'a> {
    Image(ImageSource),
    /// A note that is not an image itself.
    Note(&'a Note),
    /// A note that is not imported.
    Skipped(&'a Note),
    Nothing,
}

/// Gives a lone image or table its caption. Returns the caption if there is nowhere to put it.
fn attach_caption(blocks: &mut [Block], caption: Vec<Inline>) -> Option<Vec<Inline>> {
    if caption.is_empty() {
        return None;
    }
    let slot = match blocks {
        [Block::Image(image)] => &mut image.caption,
        [Block::Table(table)] => &mut table.caption,
        _ => return Some(caption),
    };
    if !slot.is_empty() {
        return Some(caption);
    }
    *slot = caption;
    None
}

/// The width in inline CSS. Only a resized image has one; the `width` attribute is just the
/// picture's natural size.
fn width(css: &str) -> Option<ImageWidth> {
    declarations(css)
        .find(|(property, _)| property == "width")
        .and_then(|(_, value)| parse_width(value))
}

fn parse_width(css: &str) -> Option<ImageWidth> {
    let number = |digits: &str| {
        let whole = digits.trim().split('.').next().unwrap_or_default();
        whole.parse::<u16>().ok().filter(|width| *width > 0)
    };
    if let Some(percent) = css.strip_suffix('%') {
        let percent = u8::try_from(number(percent)?.min(100)).ok()?;
        return Some(ImageWidth::Percent(percent));
    }
    number(css.strip_suffix("px")?).map(ImageWidth::Pixels)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widths() {
        assert_eq!(parse_width("50%"), Some(ImageWidth::Percent(50)));
        assert_eq!(parse_width("66.67%"), Some(ImageWidth::Percent(66)));
        assert_eq!(parse_width("250%"), Some(ImageWidth::Percent(100)));
        assert_eq!(parse_width("320px"), Some(ImageWidth::Pixels(320)));
        for bad in ["", "auto", "0%", "-5px", "3em", "99999px"] {
            assert_eq!(parse_width(bad), None, "{bad}");
        }
    }
}
