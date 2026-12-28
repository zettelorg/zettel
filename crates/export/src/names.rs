//! Names of files and folders that every system takes, made from titles that are anything at all.
//!
//! A name is in NFC, has none of `< > : " / \ | ? *`, no control character and nothing that turns the text around,
//! no white space but single spaces, no dot or space at either end, at most 80 characters and 200 bytes, shows
//! something, and is not one that Windows keeps for a device. Two names in a folder never differ only in case.
//!
//! [`Name`] is such a name. Only a [`Folder`] makes one, and no second one like it.

use std::collections::BTreeSet;

use unicode_normalization::UnicodeNormalization as _;
use zettel_api::{is_forbidden, is_invisible};

/// A path on Windows has 260 characters with all its folders, so one name must not be most of it.
pub const MAX_CHARS: usize = 80;
/// A name on Linux has at most 255 bytes, and the ending and a number come on top of this.
pub const MAX_BYTES: usize = 200;
/// What a page without a title is called, and a file whose name leaves nothing.
pub const UNTITLED: &str = "Untitled";
/// The longest ending of a file that is kept as one: `.markdown`, `.sqlite3`.
const MAX_ENDING: usize = 16;

/// One name in a folder of the archive: one that every system takes, and that no other entry of its folder has,
/// in any case. Only a [`Folder`] makes one.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Name(Box<str>);

impl Name {
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// A name that the archive itself has. A test holds each of them to the rules.
    pub(crate) fn ours(name: &'static str) -> Self {
        Self(name.into())
    }
}

/// The characters of `raw` that a name can have, with one space for all white space.
fn cleaned(raw: &str) -> String {
    let mut clean = String::with_capacity(raw.len());
    let mut space = false;
    for c in raw.nfc() {
        if c.is_whitespace() {
            space = true;
            continue;
        }
        if std::mem::take(&mut space) && !clean.is_empty() {
            clean.push(' ');
        }
        let is_odd =
            is_forbidden(c) || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*');
        clean.push(if is_odd { '_' } else { c });
    }
    clean
}

fn trimmed(name: &str) -> &str {
    name.trim_matches(|c| c == '.' || c == ' ')
}

/// The beginning of `name` that has at most so many characters and bytes, without a dot or space at its end.
fn cut(name: &str, chars: usize, bytes: usize) -> &str {
    let ends = name.char_indices().map(|(at, c)| at + c.len_utf8());
    let end = ends.take(chars).take_while(|end| *end <= bytes).last();
    trimmed(name.get(..end.unwrap_or(0)).unwrap_or_default())
}

/// Whether Windows keeps this name, with any ending, for a device.
fn is_device(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).trim_end();
    let stem = stem.to_ascii_uppercase();
    let numbered = |prefix: &str| {
        let mut number = stem.strip_prefix(prefix).unwrap_or_default().chars();
        let digit = number.next().zip(Some(number.next().is_none()));
        matches!(digit, Some(('1'..='9' | '¹' | '²' | '³', true)))
    };
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") || numbered("COM") || numbered("LPT")
}

/// A name for a page or a folder: no ending is looked for.
fn stem(title: &str) -> String {
    let clean = cleaned(title);
    let name = guarded(trimmed(&clean));
    let name = cut(&name, MAX_CHARS, MAX_BYTES);
    finished(name, "")
}

/// A name for a file, which keeps its ending if it has one.
fn file(name: &str) -> String {
    let clean = cleaned(name);
    let (stem, ending) = split(trimmed(&clean));
    let stem = guarded(stem);
    let chars = MAX_CHARS - ending.chars().count();
    let stem = cut(&stem, chars, MAX_BYTES - ending.len());
    finished(stem, ending)
}

/// The name without its ending, and the ending with its dot, or nothing.
fn split(name: &str) -> (&str, &str) {
    let Some(dot) = name.rfind('.') else {
        return (name, "");
    };
    let (stem, ending) = name.split_at(dot);
    let letters = ending.get(1..).unwrap_or_default();
    let is_one = (1..=MAX_ENDING).contains(&letters.len())
        && letters.bytes().all(|b| b.is_ascii_alphanumeric());
    if is_one && !trimmed(stem).is_empty() {
        (trimmed(stem), ending)
    } else {
        (name, "")
    }
}

/// `name` with a `_` after the name of a device, if it begins with one: `CON.txt` is the console as well.
fn guarded(name: &str) -> String {
    if !is_device(name) {
        return name.to_owned();
    }
    let (device, rest) = name.split_at(name.find('.').unwrap_or(name.len()));
    format!("{device}_{rest}")
}

fn finished(stem: &str, ending: &str) -> String {
    let shows = stem.chars().any(|c| !is_invisible(c));
    let stem = if shows { stem } else { UNTITLED };
    format!("{stem}{ending}")
}

/// The names that are taken in one folder.
#[derive(Debug, Clone, Default)]
pub struct Folder {
    /// In lower case: Windows and macOS take `Plan` and `plan` for one name.
    taken: BTreeSet<String>,
}

impl Folder {
    /// A folder in which these names are not free.
    #[must_use]
    pub fn with(taken: &[&Name]) -> Self {
        let taken = taken.iter().map(|name| name.0.to_lowercase()).collect();
        Self { taken }
    }

    /// Takes a name for a page, which is a file with this ending and a folder without it, and gives the
    /// name without the ending.
    pub fn page(&mut self, title: &str, ending: &str) -> Name {
        let wanted = stem(title);
        let name = self.free(&wanted, "", &[ending, ""]);
        for ending in [ending, ""] {
            self.taken.insert(format!("{name}{ending}").to_lowercase());
        }
        Name(name.into())
    }

    /// Says that a page has its name here already, with the folder beside it.
    pub fn has_page(&mut self, name: &Name, ending: &str) {
        for ending in [ending, ""] {
            self.taken
                .insert(format!("{}{ending}", name.0).to_lowercase());
        }
    }

    /// Takes a name for a file.
    pub fn file(&mut self, name: &str) -> Name {
        let wanted = file(name);
        let (stem, ending) = split(&wanted);
        let stem = self.free(stem, ending, &[""]);
        let name = format!("{stem}{ending}");
        self.taken.insert(name.to_lowercase());
        Name(name.into())
    }

    /// Takes a name for a folder.
    pub fn folder(&mut self, name: &str) -> Name {
        let wanted = stem(name);
        let name = self.free(&wanted, "", &[""]);
        self.taken.insert(name.to_lowercase());
        Name(name.into())
    }

    /// `stem`, or `stem 2`, `stem 3` and so on: the first that is free with `ending` and each of `others` after it.
    fn free(&self, stem: &str, ending: &str, others: &[&str]) -> String {
        let is_free = |stem: &str| {
            let taken = |other: &&str| {
                let name = format!("{stem}{ending}{other}").to_lowercase();
                self.taken.contains(&name)
            };
            !others.iter().any(taken)
        };
        if is_free(stem) {
            return stem.to_owned();
        }
        let mut numbered = (2_u64..).map(|number| {
            let number = format!(" {number}");
            let room = MAX_CHARS - ending.chars().count() - number.len();
            let stem = cut(stem, room, MAX_BYTES - ending.len() - number.len());
            format!("{stem}{number}")
        });
        // There are more numbers than names in a folder.
        numbered.find(|name| is_free(name)).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    #[test]
    fn a_name_is_one_that_every_system_takes() {
        let cases = [
            ("Trip", "Trip"),
            ("  Trip \t to\u{a0}Rome  ", "Trip to Rome"),
            ("Budget 2026/27", "Budget 2026_27"),
            ("a<b>c:d\"e/f\\g|h?i*j", "a_b_c_d_e_f_g_h_i_j"),
            ("line\none\u{7}", "line one_"),
            ("...hidden...", "hidden"),
            (". .", UNTITLED),
            ("", UNTITLED),
            ("../../etc/passwd", "_.._etc_passwd"),
            ("..", UNTITLED),
            ("CON", "CON_"),
            ("con.backup", "con_.backup"),
            ("COM¹", "COM¹_"),
            ("LPT1", "LPT1_"),
            ("COM0", "COM0"),
            ("Console", "Console"),
            // Composed: one name however it was typed.
            ("Cafe\u{301}", "Caf\u{e9}"),
            ("a\u{202e}gpj.exe", "a_gpj.exe"),
            ("e\u{301}\u{200d}", "\u{e9}\u{200d}"),
            ("\u{200b}", UNTITLED),
            ("日本語のノート", "日本語のノート"),
        ];
        for (title, name) in cases {
            assert_eq!(stem(title), name, "{title:?}");
        }
    }

    #[test]
    fn a_file_keeps_its_ending() {
        let long = "x".repeat(300);
        let cases = [
            ("map.png", "map.png".to_owned()),
            ("archive.tar.gz", "archive.tar.gz".to_owned()),
            (".gitignore", "gitignore".to_owned()),
            ("notes.", "notes".to_owned()),
            ("a/b.txt", "a_b.txt".to_owned()),
            ("nul.txt", "nul_.txt".to_owned()),
            ("no ending at all", "no ending at all".to_owned()),
            ("odd.e x t", "odd.e x t".to_owned()),
            (&format!("{long}.jpeg"), format!("{}.jpeg", "x".repeat(75))),
            (
                &format!("{}.pdf", "語".repeat(100)),
                format!("{}.pdf", "語".repeat(65)),
            ),
        ];
        for (name, safe) in cases {
            assert_eq!(file(name), safe, "{name:?}");
        }
    }

    #[test]
    fn names_that_differ_only_in_case_get_numbers() {
        let mut folder = Folder::with(&[&Name::ours("zettel"), &Name::ours("index.html")]);
        let mut page = |title: &str, ending: &str| folder.page(title, ending).as_str().to_owned();
        assert_eq!(page("Plan", ".md"), "Plan");
        assert_eq!(page("plan", ".md"), "plan 2");
        assert_eq!(page("PLAN", ".md"), "PLAN 3");
        // A file was first: the page whose folder would have its name gets another.
        assert_eq!(folder.file("Notes").as_str(), "Notes");
        let mut page = |title: &str, ending: &str| folder.page(title, ending).as_str().to_owned();
        assert_eq!(page("notes", ".md"), "notes 2");
        assert_eq!(page("Zettel", ".md"), "Zettel 2");
        assert_eq!(page("index", ".html"), "index 2");
        // A number of its own is no number of ours.
        assert_eq!(page("Plan 2", ".md"), "Plan 2 2");
        let long = "y".repeat(200);
        assert_eq!(page(&long, ".md"), "y".repeat(80));
        assert_eq!(page(&long, ".md"), format!("{} 2", "y".repeat(78)));
        // The folder of the first page, and its file.
        assert_eq!(folder.file("Plan").as_str(), "Plan 4");
        assert_eq!(folder.file("plan.MD").as_str(), "plan 4.MD");
        assert_eq!(folder.file("map.png").as_str(), "map.png");
        assert_eq!(folder.file("Map.PNG").as_str(), "Map 2.PNG");
        assert_eq!(folder.folder("Zettel").as_str(), "Zettel 3");
        // What the archive has for itself is a name by the same rules.
        for ours in [
            "zettel",
            "pages",
            "export.json",
            "index.html",
            "Left out.txt",
            "Shared with me",
        ] {
            assert!(is_safe(ours), "{ours}");
        }
    }

    /// Whether a name keeps every rule. The ending of a page comes on top of its name.
    fn is_safe(name: &str) -> bool {
        is_safe_with(name, 0)
    }

    fn is_safe_with(name: &str, ending: usize) -> bool {
        let odd = |c: char| is_forbidden(c) || "<>:\"/\\|?*".contains(c);
        name.chars().any(|c| !is_invisible(c))
            && name.chars().count() <= MAX_CHARS + ending
            && name.len() <= MAX_BYTES + ending
            && !name.contains(odd)
            && !name.contains("  ")
            && trimmed(name) == name
            && !is_device(name)
            && name.nfc().eq(name.chars())
    }

    proptest! {
        #[test]
        fn every_name_is_safe_and_alone_in_its_folder(
            titles in prop::collection::vec("\\PC{0,120}|[a-cA-C. /]{0,6}|(con|NUL|x)\\.[a-z]{0,4}", 1..40),
        ) {
            let mut folder = Folder::default();
            let mut all = BTreeSet::new();
            for (number, title) in titles.iter().enumerate() {
                let names = if number % 2 == 0 {
                    let name = folder.page(title, ".md");
                    vec![format!("{}.md", name.as_str()), name.as_str().to_owned()]
                } else {
                    vec![folder.file(title).as_str().to_owned()]
                };
                for name in names {
                    let ending = if name.ends_with(".md") && number % 2 == 0 { 3 } else { 0 };
                    prop_assert!(is_safe_with(&name, ending), "{title:?} became {name:?}");
                    prop_assert!(all.insert(name.to_lowercase()), "{name:?} twice");
                }
            }
        }
    }
}
