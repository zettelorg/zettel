//! Programs that read the page and write to it, with the very plans that the server makes for the API.

use std::sync::{Arc, Mutex};

use uuid::Uuid;
use zettel_api::{Block, BlockContent, BodyPoint, Inline, ThreadId, UserId};
use zettel_collab::{EditTicket, Input, Plan, Planned, Position};
use zettel_doc::blocks::{COMMENT_RANGE, comment_mark, read};
use zettel_doc::engine::{DocEngine, Edit, TextRange};

use super::steps::Deed;
use super::world::{Checked, World};
use crate::support::account;

/// A change that is not answered yet.
#[derive(Debug, Clone)]
pub(crate) struct Asked {
    pub(super) word: String,
    /// The words that it takes away. Whoever asked has read them.
    pub(super) removes: Vec<String>,
}

impl Asked {
    pub(super) fn writes(word: String) -> Self {
        let removes = Vec::new();
        Self { word, removes }
    }

    /// It writes no word and takes none away. The empty word is in every text.
    fn marks() -> Self {
        Self::writes(String::new())
    }
}

/// In whose name the programs write.
const PROGRAM: u128 = 9;
/// Who comments. No row is ever theirs: the server writes the mark of a comment in its own name.
pub(super) const COMMENTER: u128 = 10;

pub(super) fn commenter() -> UserId {
    account(COMMENTER)
}

fn paragraph(text: String) -> Block {
    let marks = Vec::new();
    Block::new(BlockContent::Paragraph {
        text: vec![Inline::Text { text, marks }],
    })
}

/// The text of a block. There is nothing else on the pages here.
fn text_of(block: &mut Block) -> Option<&mut String> {
    let BlockContent::Paragraph { text } = &mut block.content else {
        return None;
    };
    text.iter_mut().find_map(|inline| match inline {
        Inline::Text { text, .. } => Some(text),
        Inline::LineBreak | Inline::Mention { .. } | Inline::PageLink { .. } => None,
    })
}

impl World {
    /// The number of a change. Until it is answered, its word is promised to nobody.
    pub(super) fn ticket(&mut self, asked: Asked) -> EditTicket {
        let ticket = EditTicket(self.next_peer * 1_000 + self.api.len() as u64);
        self.next_peer += 1;
        self.oracle.given_up.insert(asked.word.clone());
        self.api.insert(ticket, asked);
        ticket
    }

    pub(crate) fn program(&mut self, at: usize, deed: Deed) -> Checked {
        if self.is_down || !self.open() {
            return Ok(());
        }
        if matches!(deed, Deed::Read | Deed::Overwrite) {
            // From the database, and not from the room: it may have more than is stored.
            let blocks = read(&self.db.document().tree().unwrap());
            self.read = Some((self.db.point(self.db.last()), blocks));
        }
        if deed == Deed::Read {
            return Ok(());
        }
        if deed == Deed::Append {
            let word = self.oracle.word();
            let blocks = vec![paragraph(word.clone())];
            let ticket = self.ticket(Asked::writes(word));
            return self.ask(ticket, Plan::append(blocks, drop));
        }
        if deed == Deed::Comment {
            return self.comment();
        }
        let Some((version, mut blocks)) = self.read.clone() else {
            return Ok(());
        };
        let word = self.oracle.correction();
        if blocks.is_empty() || matches!(deed, Deed::Rewrite | Deed::Overwrite) {
            blocks = vec![paragraph(word.clone())];
        } else {
            let index = at % blocks.len();
            change(&mut blocks, index, &word, deed);
        }
        self.replace(version, blocks, word)
    }

    /// The mark of a new thread on all the text that there is. A page without text has no place for it.
    fn comment(&mut self) -> Checked {
        let ticket = self.ticket(Asked::marks());
        let mark = comment_mark(ThreadId(Uuid::from_u128(ticket.0.into())));
        let plan = Plan::new(0, move |_, _| {
            let (range, most) = (TextRange::everything(), COMMENT_RANGE);
            Ok(vec![Edit::AddMark {
                range,
                mark,
                most,
                beside: zettel_doc::engine::Beside::Every,
            }])
        });
        self.count("comments");
        self.ask_for(commenter(), ticket, plan.as_server())
    }

    fn replace(&mut self, version: BodyPoint, blocks: Vec<Block>, word: String) -> Checked {
        let known = |blocks: &[Block]| serde_json::to_string(blocks).unwrap();
        let before = self.read.as_ref().map(|(_, blocks)| known(blocks));
        let (before, after) = (before.unwrap_or_default(), known(&blocks));
        let removed = |word: &&String| before.contains(*word) && !after.contains(*word);
        let removes = self.oracle.typed.iter().filter(removed);
        let removes: Vec<_> = removes.cloned().collect();
        self.oracle.take(&removes);
        let ticket = self.ticket(Asked { word, removes });
        let made = Arc::new(Mutex::new(None));
        let tell = {
            let made = Arc::clone(&made);
            move |planned| *made.lock().unwrap() = Some(planned)
        };
        self.ask(
            ticket,
            Plan::replace(
                version,
                blocks,
                zettel_doc::blocks::KnownThreads::default(),
                tell,
            ),
        )?;
        let made = made.lock().unwrap().take();
        match made {
            Some(Planned::Made) => {
                self.count("replaced by programs");
                // The room took it, so this is the state that it was in.
                self.check_was_read(version)
            }
            Some(Planned::Unwritable(error)) => Err(format!("it cannot be written: {error}")),
            Some(Planned::NoSection(error)) => Err(format!("it was to go under nothing: {error}")),
            None => {
                self.count("programs came too late");
                Ok(())
            }
        }
    }

    /// Everything that was stored when a program replaced the page was in the version that it had read.
    fn check_was_read(&self, version: BodyPoint) -> Checked {
        let last = self.db.point(self.db.last());
        // A room that was passed does not know of the rest, and so its change leaves that alone.
        if last == version || self.was_passed {
            return Ok(());
        }
        let (read, last) = (Position::from(version), Position::from(last));
        Err(format!(
            "{read:?} was replaced, and the page was at {last:?}"
        ))
    }

    fn ask(&mut self, ticket: EditTicket, plan: Plan) -> Checked {
        self.ask_for(account(PROGRAM), ticket, plan)
    }

    fn ask_for(&mut self, author: UserId, ticket: EditTicket, plan: Plan) -> Checked {
        self.input(Input::Edit {
            plan,
            author,
            ticket,
        })
    }

    /// The room has gone, and nobody will hear what became of their changes. The database knows.
    pub(super) fn forget_programs(&mut self) {
        let asked = std::mem::take(&mut self.api).into_values().collect();
        self.look_what_was_done(asked);
        self.forget_programs_of_the_dead();
    }

    /// The last batch of a room that has died is stored now, or never will be.
    pub(super) fn forget_programs_of_the_dead(&mut self) {
        let asked = std::mem::take(&mut self.asked_of_the_dead);
        self.look_what_was_done(asked);
    }

    fn look_what_was_done(&mut self, asked: Vec<Asked>) {
        let text = self.stored_text();
        for asked in asked {
            let is_done = text.contains(&asked.word);
            self.oracle.taken(asked.removes, is_done);
        }
    }
}

/// Puts `word` into the block, in the place of the first word that somebody typed there, or of all of it.
fn change(blocks: &mut [Block], index: usize, word: &str, deed: Deed) {
    if deed == Deed::Rearrange {
        blocks[index] = paragraph(word.to_owned());
        blocks.rotate_left(1);
        return;
    }
    let block = &mut blocks[index];
    let found = text_of(block).and_then(|text| {
        let start = text.find('w')?;
        let end = start + text[start..].find(';')? + 1;
        Some((text, start..end))
    });
    match found {
        Some((text, old)) => text.replace_range(old, word),
        None => *block = paragraph(word.to_owned()),
    }
}
