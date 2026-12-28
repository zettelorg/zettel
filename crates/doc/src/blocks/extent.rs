//! How much of a page a change is about, in numbers that say something to a person.

use std::collections::{BTreeMap, HashMap};
use std::ops::Range;

use zettel_api::{Block, BlockContent, Inline, Mark, PageId, TextKind};

use super::compare::{Fate, fates};
use super::difference::{Gap, Unit, difference};
use super::lines::{lines, lines_mut};
use super::outline::canonical;
use super::sequence::Pair;
use super::write::threads;

/// How a page differs from another version of it. Each block is counted once at most: one that has moved
/// and is different counts as changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Extent {
    /// How many there were.
    pub blocks: usize,
    pub changed: usize,
    pub moved: usize,
    pub gone: usize,
    pub new: usize,
    /// The characters of the old text that are not in the new one, from changed blocks and from those that
    /// are gone. Titles of pages and names of people do not count: they are not a part of the text.
    pub letters_gone: usize,
    /// Comments of the old text that are nowhere in the new one.
    pub comments_gone: usize,
    /// Blocks in which something that led somewhere now leads somewhere else. The words can be the same.
    pub led_elsewhere: usize,
    /// Links that there are more of, on words that were there or on new ones.
    pub links_new: usize,
    /// Blocks in which one person was named and now another one is.
    pub others_named: usize,
    /// Blocks that show another picture, or have another file.
    pub files_exchanged: usize,
    /// Mentions, links, pictures and files that are not there any more, also with the blocks they were in.
    pub things_gone: usize,
    /// Blocks in which something else is different: what is bold or struck out, a color, a tick, the kind of the
    /// block, the shape of a table. So whoever is told of none of these knows that there is only more text.
    pub formatted: usize,
}

impl Extent {
    /// Blocks belong together as for [`replace()`](super::replace()).
    #[must_use]
    pub fn between(have: &[Block], want: &[Block]) -> Self {
        let (have, want) = (canonical(have), canonical(want));
        let mut extent = Self {
            blocks: have.len(),
            comments_gone: threads(&have).difference(&threads(&want)).count(),
            ..Self::default()
        };
        for fate in fates(&have, &want) {
            match fate {
                Fate::Same(_) => {}
                Fate::Moved(_) => extent.moved += 1,
                Fate::Added { want: at } => {
                    extent.new += 1;
                    extent.links_new += Things::of(&want[at].content).links.len();
                }
                Fate::Changed(Pair {
                    have: old,
                    want: new,
                }) => {
                    let (before, after) = (&have[old], &want[new]);
                    extent.changed += 1;
                    extent.letters_gone += letters_gone(before, after);
                    extent.compare(before, after);
                }
                Fate::Removed { have: at } => {
                    let content = &have[at].content;
                    extent.gone += 1;
                    extent.letters_gone += letters(content).count();
                    extent.things_gone += Things::of(content).count();
                }
            }
        }
        extent
    }

    /// What is different in a block besides its text.
    fn compare(&mut self, before: &Block, after: &Block) {
        let (have, want) = (Things::of(&before.content), Things::of(&after.content));
        let links = Exchange::between(&have.targets(), &want.targets());
        // Two that change places lead elsewhere too, and none of them is gone.
        let is_swapped = links == Exchange::default() && swapped(&have.links, &want.links);
        self.led_elsewhere += usize::from(links.exchanged > 0 || is_swapped);
        self.links_new += links.new;
        let people = Exchange::between(&have.people, &want.people);
        self.others_named += usize::from(people.exchanged > 0);
        let files = Exchange::between(&have.files, &want.files);
        self.files_exchanged += usize::from(files.exchanged > 0);
        self.things_gone += links.gone + people.gone + files.gone;
        self.formatted += usize::from(is_formatted(before, after));
    }
}

/// How many letters somebody has written on a page. Titles of pages and names of people do not count, as in
/// [`Extent::letters_gone`].
#[must_use]
pub fn count_letters(blocks: &[Block]) -> usize {
    let letters = blocks.iter().map(|block| letters(&block.content).count());
    letters.sum()
}

/// What somebody has written in a block: its lines, code, the description of a picture, the name of a file.
fn letters(content: &BlockContent) -> impl Iterator<Item = Unit> {
    let own = match content {
        BlockContent::Code { text, .. }
        | BlockContent::Html { text, .. }
        | BlockContent::Unsupported { text, .. }
        | BlockContent::Image { alt: text, .. }
        | BlockContent::File { name: text, .. } => text.as_str(),
        // Its line is the link, written out.
        BlockContent::LinkPreview { href } | BlockContent::Embed { href } => href.as_str(),
        BlockContent::Paragraph { .. }
        | BlockContent::Heading { .. }
        | BlockContent::Bulleted { .. }
        | BlockContent::Numbered { .. }
        | BlockContent::Todo { .. }
        | BlockContent::Toggle { .. }
        | BlockContent::Quote { .. }
        | BlockContent::Callout { .. }
        | BlockContent::Divider
        | BlockContent::Table { .. }
        | BlockContent::PageLink { .. } => "",
    };
    let of_lines = lines(content)
        .into_iter()
        .flatten()
        .map(|inline| match inline {
            Inline::Text { text, .. } => text.as_str(),
            Inline::LineBreak | Inline::Mention { .. } | Inline::PageLink { .. } => "",
        });
    let texts = of_lines.chain(std::iter::once(own));
    texts.flat_map(str::chars).map(|letter| (letter, 0))
}

/// What a block has besides letters that means something to whoever reads it.
#[derive(Debug, Default)]
struct Things {
    /// The words and where they lead.
    links: Vec<(String, String)>,
    people: Vec<String>,
    files: Vec<String>,
}

impl Things {
    fn of(content: &BlockContent) -> Self {
        let mut things = Self::default();
        match content {
            BlockContent::PageLink { page_id } => things.add_page(page_id),
            BlockContent::LinkPreview { href } | BlockContent::Embed { href } => {
                let link = href.as_str().to_owned();
                things.links.push((link.clone(), link));
            }
            BlockContent::Image { file_id, .. } | BlockContent::File { file_id, .. } => {
                things.files.extend(file_id.map(|file| file.0.to_string()));
            }
            BlockContent::Paragraph { .. }
            | BlockContent::Heading { .. }
            | BlockContent::Bulleted { .. }
            | BlockContent::Numbered { .. }
            | BlockContent::Todo { .. }
            | BlockContent::Toggle { .. }
            | BlockContent::Quote { .. }
            | BlockContent::Callout { .. }
            | BlockContent::Code { .. }
            | BlockContent::Html { .. }
            | BlockContent::Divider
            | BlockContent::Table { .. }
            | BlockContent::Unsupported { .. } => {}
        }
        for line in lines(content) {
            // One link can have several pieces, with other marks on each.
            let mut open: Option<(String, String)> = None;
            for inline in line {
                let href = match inline {
                    Inline::Text { marks, .. } => marks.iter().find_map(target),
                    Inline::LineBreak | Inline::Mention { .. } | Inline::PageLink { .. } => None,
                };
                match (&mut open, inline, href) {
                    (Some((words, to)), Inline::Text { text, .. }, Some(href)) if *to == href => {
                        words.push_str(text);
                    }
                    (_, Inline::Text { text, .. }, Some(href)) => {
                        let link = (text.clone(), href.to_owned());
                        things.links.extend(open.replace(link));
                    }
                    (_, inline, _) => {
                        things.links.extend(open.take());
                        things.add(inline);
                    }
                }
            }
            things.links.extend(open);
        }
        things
    }

    fn add(&mut self, inline: &Inline) {
        match inline {
            Inline::Mention { user_id, .. } => self.people.push(user_id.0.to_string()),
            Inline::PageLink { page_id } => self.add_page(page_id),
            Inline::Text { .. } | Inline::LineBreak => {}
        }
    }

    /// Its words are the title of the page, whatever that is.
    fn add_page(&mut self, page: &PageId) {
        self.links.push((String::new(), page.0.to_string()));
    }

    fn targets(&self) -> Vec<String> {
        self.links.iter().map(|(_, to)| to.clone()).collect()
    }

    fn count(&self) -> usize {
        self.links.len() + self.people.len() + self.files.len()
    }
}

fn target(mark: &Mark) -> Option<&str> {
    match mark {
        Mark::Link { href } => Some(href.as_str()),
        Mark::Bold
        | Mark::Italic
        | Mark::Underline
        | Mark::Strike
        | Mark::Code
        | Mark::Color { .. }
        | Mark::Comment { .. } => None,
    }
}

/// How two lists of the same kind of thing differ, whatever their order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Exchange {
    /// So many are in the place of others.
    exchanged: usize,
    new: usize,
    gone: usize,
}

impl Exchange {
    fn between(have: &[String], want: &[String]) -> Self {
        let mut left: BTreeMap<&str, usize> = BTreeMap::new();
        have.iter().for_each(|it| *left.entry(it).or_default() += 1);
        let mut new = 0;
        for it in want {
            match left.get_mut(it.as_str()) {
                Some(count) if *count > 0 => *count -= 1,
                Some(_) | None => new += 1,
            }
        }
        let gone: usize = left.values().sum();
        let exchanged = gone.min(new);
        Self {
            exchanged,
            new: new - exchanged,
            gone: gone - exchanged,
        }
    }
}

/// Whether some words lead to where other words have led before.
fn swapped(have: &[(String, String)], want: &[(String, String)]) -> bool {
    let of = |words: &str, links: &[(String, String)]| -> Vec<String> {
        let links = links.iter().filter(|(it, _)| it == words);
        links.map(|(_, to)| to.clone()).collect()
    };
    want.iter().any(|(words, _)| {
        let before = of(words, have);
        !before.is_empty() && before != of(words, want)
    })
}

/// Whether anything is different that is neither text nor one of the [`Things`]: a letter that stays looks otherwise,
/// or the block itself does. Comments are counted by themselves.
fn is_formatted(before: &Block, after: &Block) -> bool {
    if before.indent != after.indent || bare(&before.content) != bare(&after.content) {
        return true;
    }
    let mut numbers = HashMap::new();
    let (have, want) = (
        formats(&before.content, &mut numbers),
        formats(&after.content, &mut numbers),
    );
    let (have_text, want_text): (Vec<Unit>, Vec<Unit>) = (
        have.iter().map(|(letter, _)| (*letter, 0)).collect(),
        want.iter().map(|(letter, _)| (*letter, 0)).collect(),
    );
    let gaps = difference(&have_text, &want_text);
    between_gaps(&gaps, have.len(), want.len()).any(|(at_have, at_want)| {
        let have = &have[at_have];
        have.iter()
            .zip(&want[at_want])
            .any(|(have, want)| have != want)
    })
}

/// The stretches that are the same in both texts.
fn between_gaps(
    gaps: &[Gap],
    have: usize,
    want: usize,
) -> impl Iterator<Item = (Range<usize>, Range<usize>)> {
    let ends = gaps.iter().map(|gap| (gap.have.end, gap.want.end));
    let starts = gaps.iter().map(|gap| (gap.have.start, gap.want.start));
    let starts = starts.chain(std::iter::once((have, want)));
    std::iter::once((0, 0)).chain(ends).zip(starts).map(
        |((from_have, from_want), (to_have, to_want))| (from_have..to_have, from_want..to_want),
    )
}

/// The letters of the lines of a block, each with a number for how it looks. A line break is one as well.
fn formats<'a>(content: &'a BlockContent, numbers: &mut HashMap<Vec<&'a Mark>, u32>) -> Vec<Unit> {
    let mut letters = Vec::new();
    for inline in lines(content).into_iter().flatten() {
        let (text, marks): (&str, &[Mark]) = match inline {
            Inline::Text { text, marks } => (text, marks),
            Inline::LineBreak => ("\n", &[]),
            Inline::Mention { .. } | Inline::PageLink { .. } => ("", &[]),
        };
        let looks = marks.iter().filter(|mark| match mark {
            Mark::Bold
            | Mark::Italic
            | Mark::Underline
            | Mark::Strike
            | Mark::Code
            | Mark::Color { .. } => true,
            Mark::Link { .. } | Mark::Comment { .. } => false,
        });
        let next = u32::try_from(numbers.len()).unwrap_or(u32::MAX);
        let number = *numbers.entry(looks.collect()).or_insert(next);
        letters.extend(text.chars().map(|letter| (letter, number)));
    }
    letters
}

/// The block without all that is counted elsewhere: its texts, and which files and pages it has. Of a block that
/// shows a link as something else, as what it does.
fn bare(content: &BlockContent) -> (Option<TextKind>, BlockContent) {
    let shown = content.as_shown_link().map(|(kind, _)| kind);
    let mut content = content.clone();
    for line in lines_mut(&mut content) {
        line.clear();
    }
    match &mut content {
        BlockContent::Code { text, .. }
        | BlockContent::Html { text, .. }
        | BlockContent::Unsupported { text, .. } => text.clear(),
        BlockContent::Image { file_id, alt, .. } => {
            *file_id = None;
            alt.clear();
        }
        BlockContent::File { file_id, name, .. } => {
            *file_id = None;
            name.clear();
        }
        // Where it leads is counted as a link.
        BlockContent::PageLink { .. }
        | BlockContent::LinkPreview { .. }
        | BlockContent::Embed { .. } => content = BlockContent::Divider,
        BlockContent::Paragraph { .. }
        | BlockContent::Heading { .. }
        | BlockContent::Bulleted { .. }
        | BlockContent::Numbered { .. }
        | BlockContent::Todo { .. }
        | BlockContent::Toggle { .. }
        | BlockContent::Quote { .. }
        | BlockContent::Callout { .. }
        | BlockContent::Divider
        | BlockContent::Table { .. } => {}
    }
    (shown, content)
}

fn letters_gone(have: &Block, want: &Block) -> usize {
    let gaps = difference(
        &letters(&have.content).collect::<Vec<_>>(),
        &letters(&want.content).collect::<Vec<_>>(),
    );
    gaps.into_iter().map(|gap| gap.have.len()).sum()
}
