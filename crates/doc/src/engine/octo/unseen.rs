//! Reads the text that an update is about to kill, from the document as it was before.

use std::collections::HashMap;

use y_octo::{TextInsert, TypeIdentity, Value, XMLElement, XMLText};

use super::convert::attribute_from_value;
use super::read::TOO_DEEP;
use super::{OctoEngine, contained, scan_own, sound};
use crate::engine::client::ClientId;
use crate::engine::config::Config;
use crate::engine::error::Fault;
use crate::engine::order::{Known, check};
use crate::engine::places::{Parent, Places};
use crate::engine::snapshot::Stored;
use crate::engine::unseen::{UnseenRanges, UnseenText, new_text, slice};
use crate::engine::update::{Holds, Id, Place, UpdateScan, utf16_len};

/// The attribute that names a block.
const BLOCK_ID: &str = "id";

/// Finds the text behind [`UnseenRanges`]. `before` is what was stored when `update` arrived, so
/// without that update, and `ranges` is what applying it returned.
///
/// It gives a piece for each stretch of text that one client wrote in one element, in the order in
/// which it reads. There can be none: some ranges hold no text. This loads the whole document, so it
/// takes as long as that.
///
/// # Errors
///
/// When the document or the update cannot be read, which was possible a moment ago.
pub fn unseen_text(
    before: &Stored<'_>,
    update: &[u8],
    ranges: &UnseenRanges,
    config: Config,
) -> Result<Vec<UnseenText>, Fault> {
    let engine = OctoEngine::load_with_garbage(before, config)
        .map_err(|error| Fault::Failed(error.to_string()))?;
    let blocks = contained(|| Blocks::read(&engine))?;
    let mut found = contained(|| blocks.text_in(ranges))?;
    found.extend(text_for_places_that_are_gone(
        &engine, &blocks, update, ranges,
    )?);
    Ok(found)
}

/// The blocks at the top of a document, in order, with the attribute that names them.
struct Blocks {
    blocks: Vec<(XMLElement, Option<String>)>,
    positions: HashMap<Id, usize>,
}

impl Blocks {
    fn read(engine: &OctoEngine) -> Self {
        let mut read = Self {
            blocks: Vec::new(),
            positions: HashMap::new(),
        };
        for block in engine
            .root
            .iter()
            .filter_map(|child| child.to_xml_element())
        {
            if let Ok(TypeIdentity::Item(id)) = block.identity() {
                let (client, clock) = (id.client, id.clock);
                read.positions
                    .insert(Id { client, clock }, read.blocks.len());
            }
            let name = block.get_attribute(BLOCK_ID);
            let name = name.map(|value| attribute_from_value(&value));
            let name = name.and_then(|value| value.as_text().map(str::to_owned));
            read.blocks.push((block, name));
        }
        read
    }

    fn name(&self, at: usize) -> Option<String> {
        self.blocks.get(at).and_then(|(_, name)| name.clone())
    }

    fn text_in(&self, ranges: &UnseenRanges) -> Vec<UnseenText> {
        let mut found = Vec::new();
        for (at, (block, _)) in self.blocks.iter().enumerate() {
            let mut texts = Vec::new();
            texts_in(block, TOO_DEEP, &mut texts);
            for (element, text) in texts {
                for (id, text) in pieces(&text, ranges) {
                    found.extend(ClientId::new(id.client).map(|client| UnseenText {
                        client,
                        clock: id.clock,
                        text,
                        element: Some(element.clone()),
                        block: self.name(at),
                        after: at.checked_sub(1).and_then(|at| self.name(at)),
                    }));
                }
            }
        }
        found
    }
}

/// Every text in an element, with the name of the element that it is directly in.
fn texts_in(element: &XMLElement, levels: usize, texts: &mut Vec<(String, XMLText)>) {
    let Some(levels) = levels.checked_sub(1) else {
        return;
    };
    for child in element.iter() {
        if let Value::XMLText(text) = &child {
            texts.push((element.tag_name(), text.clone()));
        }
        if let Value::XMLElement(element) = &child {
            texts_in(element, levels, texts);
        }
    }
}

/// The characters of a text that are in these ranges, as they read. What one client wrote is one
/// piece until something else comes in between.
fn pieces(text: &XMLText, ranges: &UnseenRanges) -> Vec<(Id, String)> {
    let mut pieces: Vec<(Id, String)> = Vec::new();
    let mut goes_on = false;
    // It fails for a text with something in it that is none, which only a crafted update makes.
    for run in text.identity_runs().unwrap_or_default() {
        let TextInsert::Text(text) = &run.insert else {
            goes_on = false;
            continue;
        };
        let clocks = run.id.clock..run.id.clock + utf16_len(text);
        let mut read = clocks.start;
        for part in ranges.within(run.id.client, &clocks) {
            goes_on &= part.start == read;
            read = part.end;
            let characters = slice(text, clocks.start, &part);
            match pieces.last_mut() {
                Some((id, piece)) if goes_on && id.client == run.id.client => {
                    piece.push_str(&characters);
                }
                Some(_) | None => pieces.push((
                    Id {
                        client: run.id.client,
                        clock: part.start,
                    },
                    characters,
                )),
            }
            goes_on = true;
        }
        goes_on &= read == clocks.end;
    }
    pieces
}

/// Text that the update brings for an element that had been deleted before. If the document still
/// tells which one that was, so does this.
fn text_for_places_that_are_gone(
    engine: &OctoEngine,
    blocks: &Blocks,
    update: &[u8],
    ranges: &UnseenRanges,
) -> Result<Vec<UnseenText>, Fault> {
    let update = scan_own(update)?;
    let is_unseen = |(id, text): &(Id, String)| {
        let clocks = id.clock..id.clock + utf16_len(text);
        !ranges.within(id.client, &clocks).is_empty()
    };
    let new = new_text(&update, &engine.clocks).into_iter();
    let new: Vec<_> = new.filter(is_unseen).collect();
    if new.is_empty() {
        return Ok(Vec::new());
    }
    let bytes = sound(|| engine.doc.encode_update_v1())?;
    let document = scan_own(&bytes)?;
    let mut places = Places::of_document(&document);
    let known = Known {
        clocks: &engine.clocks,
        places: Some(&places),
        nesting: TOO_DEEP,
    };
    let news = check(&update, known).map_err(|error| Fault::Failed(error.to_string()))?;
    places.append(news.places);
    let past = Past::new(&document, &places, blocks);

    let mut found: Vec<UnseenText> = Vec::new();
    for (id, text) in new {
        match found.last_mut() {
            Some(last) if last.clock + utf16_len(&last.text) == id.clock => {
                last.text.push_str(&text)
            }
            Some(_) | None => found.extend(past.unseen(id, text)),
        }
    }
    Ok(found)
}

/// What a document tells of elements that were deleted.
struct Past<'a> {
    places: &'a Places,
    blocks: &'a Blocks,
    /// The name of each element, and the one to its left when it was made.
    elements: HashMap<Id, (&'a str, Option<Id>)>,
    ids: HashMap<Id, &'a str>,
}

impl<'a> Past<'a> {
    fn new(document: &UpdateScan<'a>, places: &'a Places, blocks: &'a Blocks) -> Self {
        let (mut elements, mut ids) = (HashMap::new(), HashMap::new());
        for (id, step) in document.sections.iter().flat_map(|section| section.steps()) {
            let left = match step.place {
                Place::Beside { left, .. } => left,
                Place::Root | Place::In(_) | Place::Attribute(..) | Place::Nowhere => None,
            };
            if let Holds::Element(name) = step.holds {
                elements.insert(id, (name, left));
            }
            if let (Place::Attribute(element, BLOCK_ID), Holds::Word(name)) =
                (step.place, step.holds)
            {
                ids.insert(element, name);
            }
        }
        Self {
            places,
            blocks,
            elements,
            ids,
        }
    }

    fn unseen(&self, id: Id, text: String) -> Option<UnseenText> {
        let around: Vec<Id> = self.elements_around(id);
        let element = around.first().and_then(|id| self.elements.get(id));
        let block = around.last().copied();
        let name = |id: Id| self.ids.get(&id).map(|name| (*name).to_owned());
        Some(UnseenText {
            client: ClientId::new(id.client)?,
            clock: id.clock,
            text,
            element: element.map(|(name, _)| (*name).to_owned()),
            block: block.and_then(name),
            after: block.and_then(|block| self.block_before(block)),
        })
    }

    /// The elements that something is in, from the inside out.
    fn elements_around(&self, id: Id) -> Vec<Id> {
        let mut around = Vec::new();
        let mut parent = self.places.parent_of(id);
        while let Some(Parent::Item(id)) = parent {
            if self.elements.contains_key(&id) {
                around.push(id);
            }
            parent = self.places.parent_of(id);
            if around.len() > TOO_DEEP {
                break;
            }
        }
        around
    }

    /// The nearest block to the left of one that is gone which is still there.
    fn block_before(&self, block: Id) -> Option<String> {
        let mut at = block;
        for _ in 0..self.elements.len() {
            let (_, left) = self.elements.get(&at)?;
            at = (*left)?;
            if let Some(position) = self.blocks.positions.get(&at) {
                return self.blocks.name(*position);
            }
        }
        None
    }
}
