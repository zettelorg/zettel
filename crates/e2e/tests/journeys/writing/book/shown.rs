//! The words of what is written, and all of it as the lines that the database has to come to.

use serde_json::{Value, json};
use zettel_api::FileContent;

use super::{About, Book, Key};

/// What is written on a page for a title: see `PICTURE`.
pub(in crate::writing) fn line_of(title: &str) -> String {
    format!("{title} is a line")
}

/// The rest of a request for a page with this title that is made with a line and a file.
pub(in crate::writing) fn with_a_file(title: &str) -> Value {
    // More than one piece, and different each time.
    let content = title.repeat(300_000 / title.len()).into_bytes();
    let content = FileContent::try_from(content).unwrap();
    json!({
        "markdown": format!("{} [here](file:0)", line_of(title)),
        "files": [{ "content": content, "name": title }],
    })
}

impl Book {
    pub(in crate::writing) fn live_pages(&self) -> usize {
        let pages = self.pages.values();
        // The tree has no rows: their database lists them.
        let is_row = |page: &super::Written| {
            let above = page.above.map(|above| &self.pages[&above]);
            above.is_some_and(|above| above.is_database)
        };
        let shown = pages.filter(|page| page.trashed_with.is_none() && !is_row(page));
        shown.count()
    }

    /// The same lines that `PICTURE` makes of the database.
    pub(in crate::writing) fn picture(&self) -> Vec<String> {
        let title = |page: Option<Key>, none: &str| {
            page.map_or(none.to_owned(), |page| self.pages[&page].title.clone())
        };
        let pages = self.pages.values().map(|page| {
            let list = if page.is_restricted {
                "restricted"
            } else {
                "inherits"
            };
            let above = title(page.above, "the space");
            let trash = title(page.trashed_with, "nothing");
            format!("{} in {above}, {list}, trashed with {trash}", page.title)
        });
        let groups = self.groups.iter();
        let groups = groups.flat_map(|name| [format!("group {name}"), format!("logged {name}")]);
        let tags = self.tags.values().map(|tag| format!("tag {}", tag.name));
        let on_pages = self.pages.values().flat_map(|page| {
            let names = page.tags.iter().map(|tag| &self.tags[tag].name);
            names.map(|name| format!("tag {name} on {}", page.title))
        });
        let tags = tags.chain(on_pages);
        let files = self.files.iter().map(|(page, name)| {
            let page = &self.pages[page].title;
            format!("file {name} on {page}, whole")
        });
        let with_pages = self.pages.values().filter_map(|page| {
            let name = page.file.as_ref()?;
            Some(format!("file {name} on {}, whole", page.title))
        });
        let files = files.chain(with_pages);
        let comments = self.comments.iter().map(|(page, says, is_told, about)| {
            let (page, told) = (&self.pages[page].title, u8::from(*is_told));
            let about = match about {
                About::Page => "",
                About::Words(_) => ", on its words",
            };
            format!("comment {says} on {page}, told {told}{about}")
        });
        let files = files.chain(comments);
        let text = self.pages.values().flat_map(|page| {
            let lines = page.text.iter();
            lines.map(|line| format!("text {line} on {}", page.title))
        });
        let versions = self.pages.values().filter_map(|page| {
            let name = page.version.as_ref()?;
            Some(format!("version {name} of {}", page.title))
        });
        let public = self.pages.values().filter(|page| page.is_public);
        let public = public.map(|page| format!("public {}", page.title));
        let pages = pages.chain(public).chain(versions);
        let lines = pages.chain(groups).chain(tags).chain(files).chain(text);
        let mut lines: Vec<String> = lines
            .chain(self.picture_of_databases())
            .chain(self.assistant.picture())
            .chain(self.rules.picture())
            .collect();
        lines.sort();
        lines
    }
}
