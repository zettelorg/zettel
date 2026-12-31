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
pub(super) enum Use {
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
    pub(super) fn of(property: &Property) -> Self {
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
                let are_all = names.len() == count && count <= PageEdit::MAX_OTHER_NAMES;
                names.truncate(PageEdit::MAX_OTHER_NAMES);
                Self::Aliases { names, are_all }
            }
            _ => when(property).map_or(Self::Nothing, Self::Time),
        }
    }

    /// Whether the page says all of it in another place.
    pub(super) fn is_whole(&self) -> bool {
        match self {
            Self::Title(_) | Self::Time(_) => true,
            Self::Tags { are_all, .. } | Self::Aliases { are_all, .. } => *are_all,
            Self::Nothing => false,
        }
    }
}

impl Said {
    pub(super) fn read(&mut self, properties: &[Property]) {
        for property in properties {
            match Use::of(property) {
                Use::Title(title) => self.title = Some(title),
                Use::Tags { names, .. } => self.tags.extend(names),
                Use::Aliases { names, .. } => self.aliases.extend(names),
                Use::Time(When::Made(time)) => self.made = Some(time.into()),
                Use::Time(When::Changed(time)) => self.changed = Some(time.into()),
                Use::Nothing => {}
            }
        }
    }

    pub(super) fn bytes(&self) -> usize {
        let tags = self.tags.iter().chain(&self.tags_in_text);
        let tags: usize = tags.map(|tag| tag.len() + size_of::<String>()).sum();
        tags + self.heading.as_ref().map_or(0, String::len) + self.aliases.len() * 128
    }
}
