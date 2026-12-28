//! Names of files and folders that every system takes, made from titles that are anything at all, and how long
//! a path of such names may be.
//!
//! A name is in NFC, has none of `< > : " / \ | ? *`, no control character and nothing that turns the text around,
//! no white space but single spaces, no dot or space at either end, at most 80 units of UTF-16 and 200 bytes,
//! shows something, and is not one that Windows keeps for a device. Two names in a folder never differ only in
//! case, in the form of their letters or in their accents. The name of a file is none that a browser runs when it
//! is opened from a disk.
//!
//! A path has at most [`MAX_PATH`] units of UTF-16, which is how Windows counts. [`Used`] says how much of that
//! the folders above a name have taken, and a [`Folder`] gives a name only the room that is left.
//!
//! [`Name`] is such a name. Only a [`Folder`] makes one, and no second one like it.

use std::collections::BTreeSet;

use unicode_normalization::UnicodeNormalization as _;
use zettel_api::{is_forbidden, is_invisible};
use zettel_doc::media::runs_from_disk;
use zettel_text::FoldedName;

/// The longest path in an archive, in units of UTF-16.
///
/// Windows takes 259 of them for a whole path, from the letter of the drive on, in most programs. This leaves 59
/// for the folder that an archive is unpacked in, which is enough for a folder of downloads and the name of
/// the archive. In bytes it is at most 600, less than the 1,023 of macOS and the 4,095 of Linux. A lower cap
/// would cut the names of pages a few folders down to nothing that says what they are.
pub const MAX_PATH: usize = 200;
/// The longest name. Windows and macOS count a name in these units and take 255.
pub const MAX_UNITS: usize = 80;
/// A name on Linux has at most 255 bytes, and the ending and a number come on top of this.
pub const MAX_BYTES: usize = 200;
/// What a page without a title is called, and a file whose name leaves nothing.
pub const UNTITLED: &str = "Untitled";
/// The folder for the files of a page, in the folder that has its name. A page never has this name.
pub const FILES: &str = "_files";
/// What comes after the name of a file that a browser would run from a disk: it opens as text then.
pub const INERT: &str = ".txt";
/// The longest ending of a file that is kept as one: `.markdown`, `.sqlite3`.
const MAX_ENDING: usize = 16;
/// The least room for the name of a file: its ending with the dot, [`INERT`], a number, and a few letters.
const LEAST_FILE: usize = 36;
/// The least room for the name of a page. One that would have less is not put below the page above it.
const LEAST_PAGE: usize = 24;
/// What every page keeps free behind its name: the folder of its files, and the name of a file in it.
const BEHIND_A_PAGE: usize = 1 + FILES.len() + 1 + LEAST_FILE;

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

/// How long a text is in a path, as Windows counts.
fn units(text: &str) -> usize {
    text.encode_utf16().count()
}

/// How much of the longest path the folders have taken that something is in, with the `/` after each.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Used(usize);

impl Used {
    /// At the top of the archive.
    pub const NOTHING: Self = Self(0);

    /// In one folder more.
    #[must_use]
    pub fn and(self, folder: &Name) -> Self {
        Self(self.0 + units(folder.as_str()) + 1)
    }

    /// The room for the name of a page here, before its ending. `None` if that is too little for a name: the
    /// page has to go where the path is shorter.
    fn for_a_page(self) -> Option<usize> {
        let room = MAX_PATH.checked_sub(self.0 + BEHIND_A_PAGE)?;
        (room >= LEAST_PAGE).then_some(room.min(MAX_UNITS))
    }

    /// The room for the name of a file here. Every page left enough behind its name.
    fn for_a_file(self) -> usize {
        MAX_PATH.saturating_sub(self.0).clamp(LEAST_FILE, MAX_UNITS)
    }
}

/// What a name is taken for where case does not count: without its case, the form of its letters and its
/// accents. It is the folding of the search, after upper case, which makes one of `ß` and `SS`, and of `ſ` and
/// `s`. File systems fold less, and none of them folds more.
fn key(name: &str) -> FoldedName {
    FoldedName::of(&name.to_uppercase())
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

/// The beginning of `name` that has at most so many units and bytes, without a dot or space at its end.
fn cut(name: &str, most: usize, bytes: usize) -> &str {
    let mut length = 0;
    let ends = name.char_indices().map_while(|(at, c)| {
        length += c.len_utf16();
        (length <= most).then_some(at + c.len_utf8())
    });
    let end = ends.take_while(|end| *end <= bytes).last();
    trimmed(name.get(..end.unwrap_or(0)).unwrap_or_default())
}

/// Whether Windows keeps this name, with any ending, for a device.
fn is_device(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).trim_end();
    let stem = stem.to_ascii_uppercase();
    let numbered = |prefix: &str| {
        let mut number = stem.strip_prefix(prefix).unwrap_or_default().chars();
        let digit = number.next().zip(Some(number.next().is_none()));
        matches!(digit, Some(('0'..='9' | '¹' | '²' | '³', true)))
    };
    let named = matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$" | "CLOCK$"
    );
    named || numbered("COM") || numbered("LPT")
}

/// A name for a page or a folder, of at most `room` units: no ending is looked for.
fn stem(title: &str, room: usize) -> String {
    let clean = cleaned(title);
    let name = guarded(trimmed(&clean));
    shown(cut(&name, room, MAX_BYTES)).to_owned()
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

/// `stem`, or what a name is that shows nothing.
fn shown(stem: &str) -> &str {
    if stem.chars().any(|c| !is_invisible(c)) {
        stem
    } else {
        UNTITLED
    }
}

/// What became of the ending of a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ending {
    /// It has its own, or none.
    Own,
    /// [`INERT`] comes after its own, with which a browser would run it as a page.
    Inert,
}

/// The name that a file got.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileNamed {
    pub name: Name,
    pub ending: Ending,
}

/// The names that are taken in one folder.
#[derive(Debug, Clone, Default)]
pub struct Folder {
    /// As [`key`] has them: Windows and macOS take `Plan` and `plan` for one name.
    taken: BTreeSet<FoldedName>,
}

impl Folder {
    /// A folder for pages, in which the names that the archive has there itself are not free, and in none
    /// [`FILES`]: so no page is called as the folder of a page's files, and none is in one.
    #[must_use]
    pub fn of_pages(ours: &[&'static str]) -> Self {
        let taken = ours.iter().chain(&[FILES]).map(|name| key(name)).collect();
        Self { taken }
    }

    /// Takes a name for a page, which is a file with this ending and a folder without it, and gives the
    /// name without the ending. `None` if the folders above have `used` too much of a path for one.
    pub fn page(&mut self, title: &str, ending: &str, used: Used) -> Option<Name> {
        let room = used.for_a_page()?;
        let wanted = stem(title, room);
        let name = self.free(&wanted, "", &[ending, ""], room);
        for ending in [ending, ""] {
            self.taken.insert(key(&format!("{name}{ending}")));
        }
        Some(Name(name.into()))
    }

    /// Takes a name for a file. One that a browser would run when it is opened from a disk gets [`INERT`]
    /// after its ending: there a browser goes by the name, whatever the bytes are.
    pub fn file(&mut self, name: &str, used: Used) -> FileNamed {
        let room = used.for_a_file();
        let clean = cleaned(name);
        let clean = trimmed(&clean);
        let (stem, own) = split(clean);
        let (ending, kept) = if runs_from_disk(clean) {
            (format!("{own}{INERT}"), Ending::Inert)
        } else {
            (own.to_owned(), Ending::Own)
        };
        let stem = guarded(stem);
        let most = room.saturating_sub(units(&ending));
        let stem = shown(cut(&stem, most, MAX_BYTES - ending.len()));
        let stem = self.free(stem, &ending, &[""], most);
        let name = format!("{stem}{ending}");
        self.taken.insert(key(&name));
        FileNamed {
            name: Name(name.into()),
            ending: kept,
        }
    }

    /// Takes a name for a folder at the top of the archive, or for the archive.
    pub fn folder(&mut self, name: &str) -> Name {
        let wanted = stem(name, MAX_UNITS);
        let name = self.free(&wanted, "", &[""], MAX_UNITS);
        self.taken.insert(key(&name));
        Name(name.into())
    }

    /// `stem`, or `stem 2`, `stem 3` and so on, in at most `room` units: the first that is free with `ending`
    /// and each of `others` after it.
    fn free(&self, stem: &str, ending: &str, others: &[&str], room: usize) -> String {
        let is_free = |stem: &str| {
            let taken = |other: &&str| {
                let name = key(&format!("{stem}{ending}{other}"));
                self.taken.contains(&name)
            };
            !others.iter().any(taken)
        };
        if is_free(stem) {
            return stem.to_owned();
        }
        let mut numbered = (2_u64..).map(|number| {
            let number = format!(" {number}");
            let room = room.saturating_sub(number.len());
            let bytes = MAX_BYTES.saturating_sub(ending.len() + number.len());
            let stem = cut(stem, room, bytes);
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
            ("COM0", "COM0_"),
            ("lpt0.txt", "lpt0_.txt"),
            ("CONIN$", "CONIN$_"),
            ("conout$", "conout$_"),
            ("Clock$.md", "Clock$_.md"),
            ("COM10", "COM10"),
            ("Console", "Console"),
            // Composed: one name however it was typed.
            ("Cafe\u{301}", "Caf\u{e9}"),
            ("a\u{202e}gpj.exe", "a_gpj.exe"),
            ("e\u{301}\u{200d}", "\u{e9}\u{200d}"),
            ("\u{200b}", UNTITLED),
            ("日本語のノート", "日本語のノート"),
        ];
        for (title, name) in cases {
            assert_eq!(stem(title, MAX_UNITS), name, "{title:?}");
        }
        // A letter outside the first plane is two of what Windows counts.
        assert_eq!(stem(&"𝒳".repeat(60), MAX_UNITS), "𝒳".repeat(40));
        // What is left after the cut shows nothing.
        let unseen = format!("{}x", "\u{200d}".repeat(30));
        assert_eq!(stem(&unseen, 24), UNTITLED);
    }

    fn file(name: &str) -> (String, Ending) {
        let named = Folder::default().file(name, Used::NOTHING);
        (named.name.as_str().to_owned(), named.ending)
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
            assert_eq!(file(name), (safe, Ending::Own), "{name:?}");
        }
    }

    /// On a disk a browser goes by the name, so the name is what makes such a file text.
    #[test]
    fn a_file_that_a_browser_would_run_from_a_disk_is_named_as_text() {
        let long = "x".repeat(300);
        let cases = [
            ("x.html", "x.html.txt".to_owned()),
            ("index.HTM", "index.HTM.txt".to_owned()),
            ("Drawing.svg", "Drawing.svg.txt".to_owned()),
            ("page.xhtml .", "page.xhtml.txt".to_owned()),
            ("nul.html", "nul_.html.txt".to_owned()),
            ("a<b>.xml", "a_b_.xml.txt".to_owned()),
            (".html", "html".to_owned()),
            (
                &format!("{long}.html"),
                format!("{}.html.txt", "x".repeat(71)),
            ),
        ];
        for (name, safe) in cases {
            let (named, ending) = file(name);
            assert_eq!(named, safe, "{name:?}");
            let is_inert = safe.ends_with(".txt");
            assert_eq!(ending == Ending::Inert, is_inert, "{name:?}");
            assert!(!runs_from_disk(&named), "{named:?}");
        }
        // Two of them are two.
        let mut folder = Folder::default();
        let mut file = |name: &str| folder.file(name, Used::NOTHING).name.as_str().to_owned();
        assert_eq!(file("x.html"), "x.html.txt");
        assert_eq!(file("X.HTML"), "X 2.HTML.txt");
        assert_eq!(file("x.html.txt"), "x.html 2.txt");
    }

    #[test]
    fn names_that_differ_only_in_case_get_numbers() {
        let top = Used::NOTHING;
        let mut folder = Folder::of_pages(&["zettel", "index.html"]);
        fn page(folder: &mut Folder, title: &str, ending: &str) -> String {
            let name = folder.page(title, ending, Used::NOTHING);
            name.map(|name| name.as_str().to_owned()).unwrap()
        }
        assert_eq!(page(&mut folder, "Plan", ".md"), "Plan");
        assert_eq!(page(&mut folder, "plan", ".md"), "plan 2");
        assert_eq!(page(&mut folder, "PLAN", ".md"), "PLAN 3");
        // A file was first: the page whose folder would have its name gets another.
        assert_eq!(folder.file("Notes", top).name.as_str(), "Notes");
        assert_eq!(page(&mut folder, "notes", ".md"), "notes 2");
        assert_eq!(page(&mut folder, "Zettel", ".md"), "Zettel 2");
        assert_eq!(page(&mut folder, "index", ".html"), "index 2");
        // A number of its own is no number of ours.
        assert_eq!(page(&mut folder, "Plan 2", ".md"), "Plan 2 2");
        let long = "y".repeat(200);
        assert_eq!(page(&mut folder, &long, ".md"), "y".repeat(80));
        assert_eq!(
            page(&mut folder, &long, ".md"),
            format!("{} 2", "y".repeat(78))
        );
        // The folder of the first page, and its file.
        assert_eq!(folder.file("Plan", top).name.as_str(), "Plan 4");
        assert_eq!(folder.file("plan.MD", top).name.as_str(), "plan 4.MD");
        assert_eq!(folder.file("map.png", top).name.as_str(), "map.png");
        assert_eq!(folder.file("Map.PNG", top).name.as_str(), "Map 2.PNG");
        assert_eq!(folder.folder("Zettel").as_str(), "Zettel 3");
        // What the archive has for itself is a name by the same rules.
        for ours in [
            "zettel",
            "pages",
            "export.json",
            "index.html",
            "Left out.txt",
            "Shared with me",
            "Further down",
            FILES,
        ] {
            assert!(is_safe(ours, MAX_UNITS), "{ours}");
        }
    }

    /// What a file system without case takes for one name is one name here: it folds case in full, and some
    /// fold the form of a letter as well.
    #[test]
    fn names_that_some_system_takes_for_one_get_numbers() {
        for (first, second) in [
            ("s", "ſ"),
            ("οδοσ", "οδος"),
            ("i", "ı"),
            ("straße", "STRASSE"),
            ("Maße", "MASSE"),
            ("file", "ﬁle"),
            ("COM1", "com¹"),
            ("µ", "Μ"),
            ("ᾳ", "ΑΙ"),
            ("Ǆ", "ǆ"),
            ("ｐｌａｎ", "PLAN"),
            // Composed and not, which macOS takes for one.
            ("Zoë", "Zoe\u{308}"),
            // The folding of the search takes the accents too. No system does, and a number does no harm.
            ("Café", "Cafe"),
        ] {
            let mut folder = Folder::default();
            let one = folder.page(first, ".md", Used::NOTHING).unwrap();
            let two = folder.page(second, ".md", Used::NOTHING).unwrap();
            assert!(two.as_str().ends_with(" 2"), "{one:?} and {two:?}");
            let mut folder = Folder::default();
            let one = folder.file(&format!("{first}.png"), Used::NOTHING).name;
            let two = folder.file(&format!("{second}.PNG"), Used::NOTHING).name;
            assert!(two.as_str().ends_with(" 2.PNG"), "{one:?} and {two:?}");
        }
        for (first, second) in [
            ("C++", "C"),
            ("a b", "ab"),
            ("Plan 1", "Plan 2"),
            ("é", "è 2"),
        ] {
            assert_ne!(key(first), key(second), "{first:?} and {second:?}");
        }
    }

    /// A page leaves room behind its name for its files, and has none itself where too little is left.
    #[test]
    fn a_name_gets_the_room_that_the_folders_above_have_left() {
        let title = "語".repeat(100);
        let page = |used: usize| Folder::default().page(&title, ".html", Used(used));
        assert_eq!(page(0).unwrap().as_str(), "語".repeat(66));
        assert_eq!(page(100).unwrap().as_str(), "語".repeat(56));
        let last = MAX_PATH - BEHIND_A_PAGE - LEAST_PAGE;
        assert_eq!(page(last).unwrap().as_str(), "語".repeat(LEAST_PAGE));
        assert_eq!(page(last + 1), None);
        assert_eq!(page(100_000), None);
        // The deepest page with the longest name that it can have there, and a file of it.
        let deepest = page(last).unwrap();
        let files = Used(last).and(&deepest).and(&Name::ours(FILES));
        assert_eq!(files.for_a_file(), LEAST_FILE);
        let named = Folder::default().file(&format!("{title}.sqlite3.html"), files);
        assert_eq!(named.name.as_str(), format!("{}.html.txt", "語".repeat(27)));
        assert_eq!(files.0 + units(named.name.as_str()), MAX_PATH);
    }

    /// Whether a name keeps every rule in so much room. The ending of a page comes on top of its name.
    fn is_safe(name: &str, room: usize) -> bool {
        let odd = |c: char| is_forbidden(c) || "<>:\"/\\|?*".contains(c);
        name.chars().any(|c| !is_invisible(c))
            && units(name) <= room
            && name.len() <= MAX_BYTES + INERT.len()
            && !name.contains(odd)
            && !name.contains("  ")
            && trimmed(name) == name
            && !is_device(name)
            && name.nfc().eq(name.chars())
    }

    proptest! {
        #[test]
        fn every_name_is_safe_and_alone_in_its_folder(
            titles in prop::collection::vec(
                "\\PC{0,120}|[a-cA-C. /]{0,6}|(con|NUL|x|ſ|S|ﬁ|straße)\\.[a-z]{0,4}|[a-c]\\.(html|SVG|xml)",
                1..40,
            ),
            used in 0..MAX_PATH - BEHIND_A_PAGE - LEAST_PAGE,
        ) {
            let mut folder = Folder::default();
            let mut all = BTreeSet::new();
            let used = Used(used);
            let room = used.for_a_page().unwrap();
            for (number, title) in titles.iter().enumerate() {
                let names = if number % 2 == 0 {
                    let name = folder.page(title, ".md", used).map(|name| name.as_str().to_owned());
                    let name = name.unwrap();
                    vec![(format!("{name}.md"), room + 3), (name, room)]
                } else {
                    let named = folder.file(title, used);
                    let name = named.name.as_str().to_owned();
                    prop_assert!(!runs_from_disk(&name), "{title:?} became {name:?}");
                    prop_assert_eq!(named.ending == Ending::Inert, runs_from_disk(trimmed(&cleaned(title))));
                    vec![(name, used.for_a_file())]
                };
                for (name, room) in names {
                    prop_assert!(is_safe(&name, room), "{title:?} became {name:?}");
                    prop_assert!(all.insert(key(&name)), "{name:?} twice");
                }
            }
        }
    }
}
