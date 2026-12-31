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
                found.or_else(|| {
                    let name = name()?;
                    self.at(&name).or_else(|| self.ending(&name))
                })
            }
            Address::Name(name) if name.starts_with("./") || name.starts_with("../") => {
                self.at(&followed(folder, name)?)
            }
            Address::Name(name) => {
                let name = name.trim_matches('/');
                let beside = || self.at(&followed(folder, name)?);
                self.at(name).or_else(beside).or_else(|| self.ending(name))
            }
        }
    }

    /// What is at a path: a file, a note without the end of its name, or a folder.
    fn at(&self, path: &str) -> Option<Thing> {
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
        let folder = || self.folders.get(&folded(path)).copied().map(Thing::Page);
        exact(path)
            .or_else(|| exact(&format!("{path}.md")))
            .or_else(folder)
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
