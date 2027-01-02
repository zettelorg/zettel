//! The numbers of numbered lists, which are not stored.

use zettel_api::{BlockContent, Indent};

/// Follows the blocks of a page from the top and numbers the items of its lists, as the editor
/// does. An item follows the one before if there is no other block between them on their level.
#[derive(Debug, Default)]
pub struct ListNumbers {
    /// For each level, the number of its last block, if that was a numbered item.
    last: Vec<Option<u32>>,
}

/// An item of a numbered list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ListNumber {
    pub number: u32,
    pub place: ListPlace,
}

/// Where an item is in its list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListPlace {
    /// The first one, and there is no list right before.
    First,
    /// The first one of a list right after another.
    Restart,
    /// It goes on from the item before.
    Next,
}

impl ListNumbers {
    /// The number of an item without one of its own, if it came next, at this level.
    pub fn expected(&self, indent: Indent) -> u32 {
        self.before(indent).map_or(1, |last| last.saturating_add(1))
    }

    fn before(&self, indent: Indent) -> Option<u32> {
        self.last.get(usize::from(indent.get())).copied().flatten()
    }

    /// The next block, if it were an item with this start.
    pub fn item(&self, indent: Indent, start: Option<u32>) -> ListNumber {
        let expected = self.expected(indent);
        let number = start.unwrap_or(expected);
        let place = match self.before(indent) {
            None => ListPlace::First,
            Some(_) if number == expected => ListPlace::Next,
            Some(_) => ListPlace::Restart,
        };
        ListNumber { number, place }
    }

    /// The number of the next block, `None` if it is not an item of a numbered list.
    pub fn next(&mut self, indent: Indent, content: &BlockContent) -> Option<ListNumber> {
        let number = match content {
            BlockContent::Numbered { start, .. } => Some(self.item(indent, *start)),
            BlockContent::Paragraph { .. }
            | BlockContent::Heading { .. }
            | BlockContent::Bulleted { .. }
            | BlockContent::Todo { .. }
            | BlockContent::Toggle { .. }
            | BlockContent::Quote { .. }
            | BlockContent::Callout { .. }
            | BlockContent::LinkPreview { .. }
            | BlockContent::Embed { .. }
            | BlockContent::Code { .. }
            | BlockContent::Html { .. }
            | BlockContent::Divider
            | BlockContent::Contents
            | BlockContent::Image { .. }
            | BlockContent::File { .. }
            | BlockContent::PageLink { .. }
            | BlockContent::Database { .. }
            | BlockContent::Table { .. }
            | BlockContent::Unsupported { .. } => None,
        };
        self.last.resize(usize::from(indent.get()), None);
        self.last.push(number.map(|item| item.number));
        number
    }
}

#[cfg(test)]
mod tests {
    use super::ListPlace::{First, Next, Restart};
    use super::*;

    /// An indent and, for an item, the number it is given.
    type Item = (u8, Option<Option<u32>>);

    fn numbers(blocks: &[Item]) -> Vec<Option<(u32, ListPlace)>> {
        let mut numbers = ListNumbers::default();
        let number = |(indent, item): &Item| {
            let content = match item {
                Some(start) => BlockContent::Numbered {
                    start: *start,
                    text: Vec::new(),
                },
                None => BlockContent::Divider,
            };
            let number = numbers.next(Indent::try_from(*indent).unwrap(), &content);
            number.map(|item| (item.number, item.place))
        };
        blocks.iter().map(number).collect()
    }

    #[test]
    fn items_count_on_across_deeper_blocks_only() {
        const ITEM: Option<Option<u32>> = Some(None);
        let blocks = [
            (0, ITEM),
            (1, ITEM),
            (1, None),
            (1, ITEM),
            (0, ITEM),
            (1, ITEM),
            (0, None),
            (0, ITEM),
        ];
        let first = Some((1, First));
        assert_eq!(
            numbers(&blocks),
            [
                first,
                first,
                None,
                first,
                Some((2, Next)),
                first,
                None,
                first
            ]
        );
    }

    #[test]
    fn an_item_with_a_number_of_its_own_begins_a_list_unless_it_comes_next_anyway() {
        let starts = [Some(7), None, Some(9), Some(1), Some(u32::MAX), None];
        let blocks = starts.map(|start| (0, Some(start)));
        assert_eq!(
            numbers(&blocks),
            [
                (7, First),
                (8, Next),
                (9, Next),
                (1, Restart),
                (u32::MAX, Restart),
                (u32::MAX, Next),
            ]
            .map(Some)
        );
    }
}
