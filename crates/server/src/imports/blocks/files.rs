//! The files that a page needs.

use std::collections::HashMap;

use zettel_api::{Block, BlockContent, FileId, FileName, ImportWarning, Inline, LinkHref, Mark};
use zettel_doc::blocks::lines_mut;
use zettel_import::{Archive, EntryPath};

use crate::imports::tally::Tally;

/// What a file is called of whose name nothing shows.
const NAMELESS: &str = "file";

/// A file that a block or a link of the page names already, and that is still to be stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::imports) struct WantedFile {
    pub(in crate::imports) id: FileId,
    pub(in crate::imports) name: String,
    pub(in crate::imports) content: FileContent,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::imports) enum FileContent {
    /// In the archive.
    Entry(EntryPath),
    /// It was written into the text of the note.
    Embedded(Vec<u8>),
}

impl WantedFile {
    /// How large it is.
    pub(in crate::imports) fn size_in<R>(&self, archive: &Archive<R>) -> u64 {
        match &self.content {
            FileContent::Embedded(bytes) => bytes.len() as u64,
            FileContent::Entry(entry) => archive.size_of(entry).unwrap_or_default(),
        }
    }

    pub(in crate::imports) fn file_name(&self) -> Option<FileName> {
        FileName::nearest(&self.name).or_else(|| FileName::nearest(NAMELESS))
    }
}

/// The files of one note, each once however often the note names it.
#[derive(Debug)]
pub(in crate::imports) struct Files {
    pub(in crate::imports) wanted: Vec<WantedFile>,
    known: HashMap<EntryPath, FileId>,
    /// How large one may be. What is too large in the archive, the parser has left out already.
    most_bytes: u64,
}

impl Files {
    pub(in crate::imports) fn new(most_bytes: u64) -> Self {
        Self {
            wanted: Vec::new(),
            known: HashMap::new(),
            most_bytes,
        }
    }

    /// `None` if the file is too large.
    pub(in crate::imports) fn entry(
        &mut self,
        entry: &EntryPath,
        name: &str,
        tally: &mut Tally,
    ) -> Option<FileId> {
        if let Some(known) = self.known.get(entry) {
            return Some(*known);
        }
        let id = self.add(FileContent::Entry(entry.clone()), name, tally)?;
        self.known.insert(entry.clone(), id);
        Some(id)
    }

    pub(in crate::imports) fn add(
        &mut self,
        content: FileContent,
        name: &str,
        tally: &mut Tally,
    ) -> Option<FileId> {
        if let FileContent::Embedded(bytes) = &content
            && bytes.len() as u64 > self.most_bytes
        {
            tally.once(ImportWarning::FilesLeftOut);
            return None;
        }
        let id = FileId::generate();
        self.wanted.push(WantedFile {
            id,
            name: name.to_owned(),
            content,
        });
        Some(id)
    }
}

/// Has `blocks` name other files, or none in the place of one. Their names stay.
pub(in crate::imports) fn change_files(
    blocks: &mut [Block],
    changes: &HashMap<FileId, Option<FileId>>,
) {
    if changes.is_empty() {
        return;
    }
    let addresses = changes.iter();
    let addresses: HashMap<LinkHref, Option<LinkHref>> = addresses
        .map(|(from, to)| (LinkHref::file(*from), to.map(LinkHref::file)))
        .collect();
    for block in blocks {
        if let BlockContent::Image { file_id, .. } | BlockContent::File { file_id, .. } =
            &mut block.content
        {
            *file_id = file_id.and_then(|id| changes.get(&id).copied().unwrap_or(Some(id)));
        }
        for inline in lines_mut(&mut block.content).into_iter().flatten() {
            if let Inline::Text { marks, .. } = inline {
                marks.retain_mut(|mark| stays(mark, &addresses));
            }
        }
    }
}

fn stays(mark: &mut Mark, addresses: &HashMap<LinkHref, Option<LinkHref>>) -> bool {
    let Mark::Link { href } = mark else {
        return true;
    };
    match addresses.get(href) {
        None => true,
        Some(None) => false,
        Some(Some(other)) => {
            href.clone_from(other);
            true
        }
    }
}
