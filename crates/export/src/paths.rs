//! Where an entry is in the archive, and how one entry links to another.

use zettel_api::PageId;
use zettel_doc::markdown::RelativeAddress;

use crate::names::Name;

/// The folder with the files for Zettel.
pub(crate) const OURS: &str = "zettel";
const PAGES: &str = "pages";
const MANIFEST: &str = "export.json";
/// The folder for pages whose space the reader cannot open.
pub(crate) const SHARED: &str = "Shared with me";
pub(crate) const LEFT_OUT: &str = "Left out.txt";
/// The folder for pages that are so far down in the tree that their path would be too long below the page
/// above them.
pub(crate) const FURTHER: &str = "Further down";
pub(crate) const INDEX: &str = "index.html";

/// The path of an entry: [names](Name) with `/` between them. So it is never absolute, never leads upwards, and
/// every system can make a file of it. Only the plan of an archive makes one, and the few here that every archive
/// has.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EntryPath(String);

impl EntryPath {
    /// The entry `name` with `ending` in the folders `above`, from the top down.
    pub(crate) fn new<'a>(
        above: impl IntoIterator<Item = &'a Name>,
        name: &Name,
        ending: &str,
    ) -> Self {
        let mut path = String::new();
        for folder in above {
            path.push_str(folder.as_str());
            path.push('/');
        }
        path.push_str(name.as_str());
        path.push_str(ending);
        Self(path)
    }

    fn ours(names: &[&'static str]) -> Self {
        Self(names.join("/"))
    }

    /// The file that says what the archive is. It is the last entry.
    #[must_use]
    pub fn manifest() -> Self {
        Self::ours(&[OURS, MANIFEST])
    }

    /// The file with everything about one page.
    #[must_use]
    pub fn record(page: PageId) -> Self {
        Self(format!("{OURS}/{PAGES}/{}.json", page.0))
    }

    /// The tree with links, in an export as HTML.
    #[must_use]
    pub fn index() -> Self {
        Self::ours(&[INDEX])
    }

    /// The list of what is missing.
    #[must_use]
    pub fn left_out() -> Self {
        Self::ours(&[LEFT_OUT])
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The folders from the top down, and then the name of the entry.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.0.split('/')
    }

    /// How a file in the folders `from`, from the top down, links to this entry.
    #[must_use]
    pub fn seen_from<'a>(&self, from: impl IntoIterator<Item = &'a Name>) -> RelativeAddress {
        let names: Vec<&str> = self.names().collect();
        let from: Vec<&Name> = from.into_iter().collect();
        // The last name is the entry itself, and never a folder that both are in.
        let folders = names.iter().take(names.len().saturating_sub(1));
        let same = |(folder, name): &(&&Name, &&str)| folder.as_str() == **name;
        let shared = from.iter().zip(folders).take_while(same).count();
        RelativeAddress::new(from.len() - shared, names.into_iter().skip(shared))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(names: &[&'static str]) -> EntryPath {
        let (last, above) = names.split_last().unwrap();
        let above: Vec<Name> = above.iter().map(|name| Name::ours(name)).collect();
        EntryPath::new(&above, &Name::ours(last), "")
    }

    #[test]
    fn a_link_goes_up_to_the_folder_that_both_are_in() {
        let cases: [(&[&str], &[&str], &str); 8] = [
            (&[], &["Trip.md"], "Trip.md"),
            (&[], &["Trip", "map 1.png"], "Trip/map%201.png"),
            (&["General"], &["General", "Trip.md"], "Trip.md"),
            (&["General", "Trip"], &["General", "Plan.md"], "../Plan.md"),
            (
                &["General", "Trip"],
                &["Work", "Trip", "Plan.md"],
                "../../Work/Trip/Plan.md",
            ),
            (&["General", "Trip"], &["index.html"], "../../index.html"),
            // A page and the folder of what belongs to it have one name.
            (&["Trip"], &["Trip"], "../Trip"),
            (&["Trip", "Trip"], &["Trip", "Trip", "Trip.md"], "Trip.md"),
        ];
        for (from, to, address) in cases {
            let from: Vec<Name> = from.iter().map(|name| Name::ours(name)).collect();
            assert_eq!(
                path(to).seen_from(&from).as_str(),
                address,
                "{from:?} to {to:?}"
            );
        }
    }

    #[test]
    fn the_entries_of_every_archive() {
        let page = PageId(uuid::Uuid::from_u128(7));
        let record = "zettel/pages/00000000-0000-0000-0000-000000000007.json";
        assert_eq!(EntryPath::record(page).as_str(), record);
        assert_eq!(EntryPath::manifest().as_str(), "zettel/export.json");
        assert_eq!(EntryPath::index().as_str(), "index.html");
        assert_eq!(EntryPath::left_out().as_str(), "Left out.txt");
    }
}
