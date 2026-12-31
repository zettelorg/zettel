//! What a note says of itself at its top, and what of that a page has in a place of its own.

use zettel_api::{OtherName, PageEdit, PageTitle, TagName, Timestamp};

use super::dates::{When, plain, when};
use super::front::{Property, Value};

/// What a note says of itself.
#[derive(Debug, Default)]
pub(super) struct Said {
    pub(super) title: Option<PageTitle>,
    pub(super) heading: Option<String>,
    pub(super) aliases: Vec<OtherName>,
    pub(super) tags: Vec<String>,
    /// The `#tags` in its text, which are none in a text that is not of Obsidian.
    pub(super) tags_in_text: Vec<String>,
    pub(super) made: Option<Timestamp>,
    pub(super) changed: Option<Timestamp>,
}

/// What a page takes over from a property.
enum Use {
    Title(PageTitle),
    Tags {
        names: Vec<String>,
        are_all: bool,
    },
    Aliases {
        names: Vec<OtherName>,
        are_all: bool,
    },
    Time(When),
    Nothing,
}

impl Use {
    /// The one place that says it: what is not used, or not all of it, stays on the page.
    fn of(property: &Property) -> Self {
        let texts = property.value.texts();
        match &*plain(&property.name) {
            "title" => {
                let title = match texts {
                    [title] if !title.trim().is_empty() => PageTitle::try_from(title.clone()).ok(),
                    _ => None,
                };
                title.map_or(Self::Nothing, Self::Title)
            }
            "tags" | "tag" => {
                // `a b` are two tags, and in `how to, setup` there are two as well.
                let is_list = matches!(property.value, Value::Several(_));
                let has_comma = texts.iter().any(|text| text.contains(','));
                let is_end = |c: char| c == ',' || !is_list && !has_comma && c.is_whitespace();
                let names = texts.iter().flat_map(|text| text.split(is_end));
                let names = names.map(|name| name.trim().trim_start_matches('#'));
                let names: Vec<String> = names
                    .filter(|it| !it.is_empty())
                    .map(str::to_owned)
                    .collect();
                let are_all = names
                    .iter()
                    .all(|name| TagName::try_from(name.clone()).is_ok());
                Self::Tags { names, are_all }
            }
            "aliases" | "alias" => {
                let texts = texts.iter().filter(|text| !text.trim().is_empty());
                let names: Vec<_> = texts
                    .map(|text| OtherName::try_from(text.clone()))
                    .collect();
                let count = names.len();
                let mut names: Vec<OtherName> = names.into_iter().filter_map(Result::ok).collect();
                let are_all = names.len() == count;
                names.truncate(PageEdit::MAX_OTHER_NAMES);
                Self::Aliases { names, are_all }
            }
            _ => when(property).map_or(Self::Nothing, Self::Time),
        }
    }
}

impl Said {
    /// Takes over what a page has a place for, and returns the properties that are not used, or not all of them. Of two that say
    /// the same kind of thing the first counts, and the other one stays.
    pub(super) fn read(&mut self, properties: Vec<Property>) -> Vec<Property> {
        let is_left = |property: &Property| !self.takes(Use::of(property));
        properties.into_iter().filter(is_left).collect()
    }

    /// Whether the page says all of it in another place.
    fn takes(&mut self, used: Use) -> bool {
        match used {
            Use::Title(title) => is_first(&mut self.title, title),
            Use::Time(When::Made(time)) => is_first(&mut self.made, time.into()),
            Use::Time(When::Changed(time)) => is_first(&mut self.changed, time.into()),
            Use::Tags { names, are_all } => {
                self.tags.extend(names);
                are_all
            }
            Use::Aliases { names, are_all } => {
                self.aliases.extend(names);
                // There has to be room for the name of the file as well.
                are_all && self.aliases.len() < PageEdit::MAX_OTHER_NAMES
            }
            Use::Nothing => false,
        }
    }

    pub(super) fn bytes(&self) -> usize {
        let tags = self.tags.iter().chain(&self.tags_in_text);
        let tags: usize = tags.map(|tag| tag.len() + size_of::<String>()).sum();
        tags + self.heading.as_ref().map_or(0, String::len) + self.aliases.len() * 128
    }
}

fn is_first<T>(place: &mut Option<T>, value: T) -> bool {
    let is_first = place.is_none();
    place.get_or_insert(value);
    is_first
}
