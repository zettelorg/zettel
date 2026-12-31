//! The lexemes words are indexed under.

use super::kin::kin;
use super::stem::{inflected, stem};

/// Marks what the inflections of a word have in common. No folded word contains it, so it never collides with a word as
/// written.
const FORM_MARK: char = '=';
/// Marks the stem of a word that is only derived from others with that stem.
const MARK: char = '~';
/// Marks the first letters of several words.
const INITIALS_MARK: char = '@';
/// Marks what is left of a word without its ending.
const KIN_MARK: char = '^';
/// Marks a part of a name. No folded word contains it either.
const PART_MARK: char = '+';

/// Marks an option of a command, which begins with one.
const OPTION_MARK: char = '-';

/// Something a page can contain and a query can ask for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Lexeme {
    /// A folded word, a compound in one word, or a pair of characters.
    Exact(String),
    /// A folded word inside a `camelCase` name. Kept apart from words as written, so that quotes
    /// and exclusions do not see `java` in `JavaScript`.
    Part(String),
    /// What the inflections of a word have in common ([`inflected`]), if that is not the word itself, or of any part.
    Form(String),
    /// The stem of a word, if that is another one.
    Stem(String),
    /// What [`kin`] leaves of a word, if that is another word and no stem of it.
    Kin(String),
    /// The first letters of words of a title.
    Initials(String),
    /// Two letters behind a dash, as in `tar -xf`: whether a page has some says what the same letters mean in a query.
    Option(String),
}

impl Lexeme {
    /// What everything but a word as written begins with.
    pub(super) const MARKS: [char; 6] = [
        MARK,
        FORM_MARK,
        PART_MARK,
        KIN_MARK,
        INITIALS_MARK,
        OPTION_MARK,
    ];

    /// The lexeme as the index stores it.
    pub(super) fn stored(&self) -> String {
        match self {
            Self::Exact(text) => text.clone(),
            Self::Part(text) => format!("{PART_MARK}{text}"),
            Self::Form(form) => format!("{FORM_MARK}{form}"),
            Self::Stem(stem) => format!("{MARK}{stem}"),
            Self::Kin(kin) => format!("{KIN_MARK}{kin}"),
            Self::Initials(text) => format!("{INITIALS_MARK}{text}"),
            Self::Option(text) => format!("{OPTION_MARK}{text}"),
        }
    }

    /// What else this lexeme is indexed under. What is the word itself is left out, because queries look for that as a word
    /// too. They do not look for it as a part.
    pub(super) fn others(&self) -> Vec<Self> {
        let (text, is_word) = match self {
            Self::Exact(text) => (text, true),
            Self::Part(text) => (text, false),
            Self::Form(_) | Self::Stem(_) | Self::Kin(_) | Self::Initials(_) | Self::Option(_) => {
                return Vec::new();
            }
        };
        let form = inflected(text);
        let stem = stem(text).filter(|stem| form.as_ref() != Some(stem));
        let is_new = |other: &String| form.as_ref() != Some(other) && stem.as_ref() != Some(other);
        let kin = kin(text).filter(|kin| is_word && is_new(kin));
        let others = [
            form.clone().map(Self::Form),
            stem.clone().map(Self::Stem),
            kin.map(Self::Kin),
        ];
        let is_other = |other: &Self| match other {
            Self::Form(other) | Self::Stem(other) | Self::Kin(other) => !is_word || other != text,
            Self::Exact(_) | Self::Part(_) | Self::Initials(_) | Self::Option(_) => false,
        };
        others.into_iter().flatten().filter(is_other).collect()
    }
}
