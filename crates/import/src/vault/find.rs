//! Where the addresses in a note lead.

use percent_encoding::percent_decode_str;
use zettel_doc::markdown::Address;

use super::names::folded;
use super::{Thing, Vault};

impl<R> Vault<R> {
    pub(super) fn find(&self, folder: &str, address: Address<'_>, is_vault: bool) -> Option<Thing> {
        match address {
            Address::Embedded(_) => None,
            Address::Relative(address) => {
                let address = percent_decode_str(address).decode_utf8_lossy();
                let found = self.at(&followed(folder, &address)?);
                // Obsidian takes such an address for a name as well.
                let is_name = is_vault && !address.split('/').any(|name| name == "..");
                let name = || followed("", &address).filter(|name| is_name && !name.is_empty());
                found.or_else(|| self.named("", &name()?))
            }
            Address::Name(name) if name.starts_with("./") || name.starts_with("../") => {
                self.at(&followed(folder, name)?)
            }
            Address::Name(name) => self.named(folder, name.trim_matches('/')),
        }
    }

    /// What a name in double brackets means. Obsidian knows no pages of folders, so a note anywhere comes before one.
    fn named(&self, folder: &str, name: &str) -> Option<Thing> {
        let beside = followed(folder, name);
        let beside = || beside.as_deref();
        self.file_at_path(name)
            .or_else(|| self.file_at_path(beside()?))
            .or_else(|| self.ending(name))
            .or_else(|| self.folder(name))
            .or_else(|| self.folder(beside()?))
    }

    /// What is at a path: a file, a note without the end of its name, or a folder.
    fn at(&self, path: &str) -> Option<Thing> {
        self.file_at_path(path).or_else(|| self.folder(path))
    }

    fn folder(&self, path: &str) -> Option<Thing> {
        self.folders.get(&folded(path)).copied().map(Thing::Page)
    }

    fn file_at_path(&self, path: &str) -> Option<Thing> {
        let exact = |path: &str| {
            let whole = self.paths.first()?.as_str().get(..self.root)?;
            let whole = format!("{whole}{path}");
            let place = self
                .paths
                .binary_search_by(|other| other.as_str().cmp(&whole));
            let place = place
                .ok()
                .or_else(|| usize::try_from(self.names.exact(path)?).ok())?;
            self.things.get(place).copied()
        };
        exact(path).or_else(|| exact(&format!("{path}.md")))
    }

    fn ending(&self, path: &str) -> Option<Thing> {
        let place = self.names.ending(path);
        let place = place.or_else(|| self.names.ending(&format!("{path}.md")))?;
        self.things.get(usize::try_from(place).ok()?).copied()
    }
}

/// Where an address leads from a folder. `None` if that is above the top.
fn followed(folder: &str, address: &str) -> Option<String> {
    let from = if address.starts_with('/') { "" } else { folder };
    let mut names: Vec<&str> = from.split('/').filter(|name| !name.is_empty()).collect();
    for name in address.split('/') {
        match name {
            "" | "." => {}
            ".." => {
                names.pop()?;
            }
            name => names.push(name),
        }
    }
    Some(names.join("/"))
}
