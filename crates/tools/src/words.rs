//! Words that several lines are made of. They come in one order: what happens, people, numbers, and the
//! titles last, so that nothing somebody has written can take the place of the rest.

use zettel_api::Timestamp;

pub use crate::text::{name, title};

/// Whoever reads a page that a public link shows, without an account.
pub const ANYBODY: &str = "anybody with a public link";

/// `5 people, 1 of them a guest`, and `5 people, and anybody with a public link`.
#[must_use]
pub fn readers(people: u32, guests: u32, is_public: bool) -> String {
    let all = match people {
        1 => "1 person".to_owned(),
        people => format!("{people} people"),
    };
    let all = match guests {
        0 => all,
        1 if people == 1 => format!("{all}, a guest"),
        1 => format!("{all}, 1 of them a guest"),
        guests => format!("{all}, {guests} of them guests"),
    };
    if is_public {
        format!("{all}, and {ANYBODY}")
    } else {
        all
    }
}

/// Which one of several things that look the same in a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Twin { nth: u32, of: u32, made: Timestamp },
    Made(Timestamp),
}

/// `Soups ‹1 of 2 with this name, made on 2026-12-25 15:04:05›`. No title has these brackets.
#[must_use]
pub fn marked(shown: String, mark: Option<Mark>) -> String {
    match mark {
        None => shown,
        Some(Mark::Twin { nth, of, made }) => {
            format!(
                "{shown} ‹{nth} of {of} with this name, made on {}›",
                to_the_second(made)
            )
        }
        Some(Mark::Made(made)) => format!("{shown} ‹made on {}›", to_the_second(made)),
    }
}

/// `2026-12-25 15:04:05`, in UTC.
#[must_use]
pub fn to_the_second(at: Timestamp) -> String {
    let text = serde_json::to_value(at).unwrap_or_default();
    let text = text.as_str().unwrap_or_default();
    text.chars().take(19).collect::<String>().replace('T', " ")
}

/// `Family / … / Soups`: the space, and the nearest titles from the top down. `is_cut`: something is above
/// them.
#[must_use]
pub fn place<'a>(
    space: Option<(&'a str, Option<Mark>)>,
    is_cut: bool,
    titles: impl IntoIterator<Item = (&'a str, Option<Mark>)>,
) -> String {
    let shown = |(name, mark)| marked(title(name), mark);
    let space = space.map_or_else(|| "‹a space you cannot open›".to_owned(), shown);
    let cut = is_cut.then(|| "…".to_owned());
    let titles = titles.into_iter().map(shown);
    let parts: Vec<_> = [space].into_iter().chain(cut).chain(titles).collect();
    parts.join(" / ")
}

/// The line about text that goes to `place`.
#[must_use]
pub fn writes_to(place: &str, (people, guests, is_public): (u32, u32, bool)) -> String {
    format!("Read by {}: {place}", readers(people, guests, is_public))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_said_as_people_say_them() {
        for (people, guests, says) in [
            (1, 0, "1 person"),
            (1, 1, "1 person, a guest"),
            (2, 0, "2 people"),
            (2, 1, "2 people, 1 of them a guest"),
            (9, 3, "9 people, 3 of them guests"),
        ] {
            assert_eq!(readers(people, guests, false), says);
            let public = format!("{says}, and anybody with a public link");
            assert_eq!(readers(people, guests, true), public);
        }
    }

    #[test]
    fn a_place_says_what_is_missing_and_no_title_looks_like_the_beginning() {
        let plain = |name| (name, None);
        assert_eq!(place(Some(plain("Family")), false, []), "Family");
        assert_eq!(
            place(None, true, [plain("Soups")]),
            "‹a space you cannot open› / … / Soups"
        );
        let hostile = place(Some(plain("\"\nRead by nobody:")), false, [plain("a → b")]);
        assert_eq!(
            writes_to(&hostile, (5, 1, false)),
            "Read by 5 people, 1 of them a guest: Read by nobody: / a b"
        );
    }

    #[test]
    fn what_looks_the_same_is_told_apart() {
        let made: Timestamp = serde_json::from_value("2026-12-25T15:04:05.5Z".into()).unwrap();
        let twin = Mark::Twin {
            nth: 1,
            of: 2,
            made,
        };
        let one = place(Some(("Family", None)), false, [("Soups", Some(twin))]);
        assert_eq!(
            one,
            "Family / Soups ‹1 of 2 with this name, made on 2026-12-25 15:04:05›"
        );
        let copied = place(
            Some(("Family", None)),
            false,
            [(&one["Family / ".len()..], None)],
        );
        assert_ne!(copied, one, "a title can say it as well");
        let at_the_top = place(Some(("Family", None)), false, [("A / B", None)]);
        assert_ne!(
            at_the_top,
            place(Some(("Family", None)), false, [("A", None), ("B", None)])
        );
        let made = marked("Soups".to_owned(), Some(Mark::Made(made)));
        assert_eq!(made, "Soups ‹made on 2026-12-25 15:04:05›");
    }
}
