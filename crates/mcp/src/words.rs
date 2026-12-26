//! Words that several lines are made of. They come in one order: what happens, people, numbers, and the
//! titles last, so that nothing somebody has written can take the place of the rest.

pub use crate::text::{name, title};

/// `5 people, 1 of them a guest`.
#[must_use]
pub fn readers(people: u32, guests: u32) -> String {
    let all = match people {
        1 => "1 person".to_owned(),
        people => format!("{people} people"),
    };
    match guests {
        0 => all,
        1 if people == 1 => format!("{all}, a guest"),
        1 => format!("{all}, 1 of them a guest"),
        guests => format!("{all}, {guests} of them guests"),
    }
}

/// `Family / … / Soups`: the space, and the nearest titles from the top down. `is_cut`: something is above
/// them.
#[must_use]
pub fn place<'a>(
    space: Option<&str>,
    is_cut: bool,
    titles: impl IntoIterator<Item = &'a str>,
) -> String {
    let space = space.map_or_else(|| "(a space you cannot open)".to_owned(), title);
    let cut = is_cut.then(|| "…".to_owned());
    let titles = titles.into_iter().map(title);
    let parts: Vec<_> = [space].into_iter().chain(cut).chain(titles).collect();
    parts.join(" / ")
}

/// The line about text that goes to `place`.
#[must_use]
pub fn writes_to(place: &str, (people, guests): (u32, u32)) -> String {
    format!("Read by {}: {place}", readers(people, guests))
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
            assert_eq!(readers(people, guests), says);
        }
    }

    #[test]
    fn a_place_says_what_is_missing_and_no_title_looks_like_the_beginning() {
        assert_eq!(place(Some("Family"), false, []), "Family");
        assert_eq!(
            place(None, true, ["Soups"]),
            "(a space you cannot open) / … / Soups"
        );
        let hostile = place(Some("\"\nRead by nobody:"), false, ["a → b"]);
        assert_eq!(
            writes_to(&hostile, (5, 1)),
            "Read by 5 people, 1 of them a guest: Read by nobody: / a b"
        );
    }
}
