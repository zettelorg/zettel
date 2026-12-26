//! Reads what a page has inserted as texts that were typed into each other.
//!
//! Somebody types one letter into a sentence that is lost, before they hear of that. Then two texts are
//! lost, and their page puts both back as what it is by now: one sentence with a letter more. The letter
//! alone could be found anywhere in there, and would take one of the sentence. So this goes from one
//! letter to the next, and each is the next one of the text that it is in, or the first one of another
//! text that begins there. That one has to end before the text around it goes on.

use std::collections::HashMap;

use super::{Added, Piece, Use};

/// Texts in texts in texts. Nobody goes deeper before they hear that the first one is gone.
const MOST_LEVELS: usize = 16;
/// How many texts some letters are read as. Few come first: that is the likeliest, and a wrong text leads
/// to many more wrong ones.
const HOW_MANY: [usize; 9] = [1, 2, 3, 4, 6, 8, 16, 64, usize::MAX];
/// Going back, and remembering where to, costs more than reading a letter.
const STEPS_FOR_A_WAY: usize = 8;
/// How many times over the letters may be read, to try all that they could be. What cannot be read must
/// not use up the steps that all have together.
const MOST_TIMES: usize = 1_024;

/// All named texts, by their first letters. Those that have been found already can stand somewhere too:
/// they are a reason for what is there, and no proof of anything any more.
pub(super) struct Texts<'a> {
    pieces: &'a [Piece],
    /// Texts of the same letters are together: at one place it makes no difference which of them is tried.
    by_first: HashMap<char, Vec<Vec<usize>>>,
    is_open: Vec<bool>,
}

impl<'a> Texts<'a> {
    pub(super) fn new(pieces: &'a [Piece]) -> Self {
        let mut same: HashMap<&[char], usize> = HashMap::new();
        let mut by_first: HashMap<char, Vec<Vec<usize>>> = HashMap::new();
        for (index, piece) in pieces.iter().enumerate() {
            let Some(first) = piece.letters.first() else {
                continue;
            };
            let texts = by_first.entry(*first).or_default();
            let count = texts.len();
            let group = *same.entry(&piece.letters).or_insert(count);
            match texts.get_mut(group) {
                Some(texts) => texts.push(index),
                None => texts.push(vec![index]),
            }
        }
        let is_open = vec![true; pieces.len()];
        Self {
            pieces,
            by_first,
            is_open,
        }
    }

    pub(super) fn is_open(&self, text: usize) -> bool {
        self.is_open.get(text) == Some(&true)
    }

    pub(super) fn close(&mut self, text: usize) {
        if let Some(is_open) = self.is_open.get_mut(text) {
            *is_open = false;
        }
    }

    pub(super) fn count_open(&self) -> usize {
        self.is_open.iter().filter(|is_open| **is_open).count()
    }

    fn letter(&self, (text, at): (usize, usize)) -> Option<char> {
        self.pieces.get(text)?.letters.get(at).copied()
    }

    fn that_begin_with(&self, letter: char) -> &[Vec<usize>] {
        let texts = self.by_first.get(&letter);
        texts.map(Vec::as_slice).unwrap_or_default()
    }
}

/// How far some letters have been read.
#[derive(Debug, Clone, Default)]
struct State {
    at: usize,
    /// The texts that the next letter is in the middle of, and how much of each was there.
    levels: Vec<(usize, usize)>,
    /// How many letters have been told whose they are, and how many texts have begun.
    owned: usize,
    begun: usize,
}

/// Each letter that was read, with the text that it is of.
pub(super) type Owners = Vec<(usize, usize)>;

struct Reader<'a> {
    added: &'a Added,
    texts: &'a Texts<'a>,
    most_texts: usize,
    state: State,
    owners: Owners,
    begun: Vec<usize>,
    /// Where something else could have been read, and how many texts were tried there as beginning.
    ways: Vec<(State, usize)>,
    steps: usize,
}

impl Added {
    /// The letters of a part, if all of it is named texts, in each other or one after the other.
    pub(super) fn read_part(&mut self, part: usize, texts: &Texts<'_>) -> Option<Owners> {
        let places = self.places_of(part);
        let uses = self.uses.get(places.clone()).unwrap_or_default();
        if places.is_empty() || uses.iter().any(|is_for| *is_for != Use::Free) {
            return None;
        }
        let most = places.len();
        self.read(places.start, None, most, texts, |state| {
            state.at == places.end && state.levels.is_empty()
        })
    }

    /// The last place where this text is, with others in the middle of it.
    pub(super) fn find_woven(&mut self, text: usize, texts: &Texts<'_>) -> Option<Owners> {
        let piece = texts.pieces.get(text)?;
        let first = piece.letters.first()?;
        for start in (self.after(piece.last())..self.letters.len()).rev() {
            self.steps = self.steps.checked_sub(1)?;
            if self.letters.get(start) != Some(first) || self.uses.get(start) != Some(&Use::Free) {
                continue;
            }
            let most = piece.letters.len();
            let found = self.read(start, Some(text), most, texts, |state| {
                state.levels.is_empty()
            });
            if found.is_some() {
                return found;
            }
        }
        None
    }

    fn read(
        &mut self,
        start: usize,
        text: Option<usize>,
        letters: usize,
        texts: &Texts<'_>,
        is_done: impl Fn(&State) -> bool,
    ) -> Option<Owners> {
        let most = letters
            .saturating_add(64)
            .saturating_mul(MOST_TIMES)
            .min(self.steps);
        let mut left = most;
        let mut found = None;
        for texts_in_it in HOW_MANY {
            // Not all of it, so that something is left for more texts.
            let steps = left / 3;
            let mut reader = Reader {
                added: self,
                texts,
                most_texts: texts_in_it,
                state: State {
                    at: start,
                    ..State::default()
                },
                owners: Vec::new(),
                begun: Vec::new(),
                ways: Vec::new(),
                steps,
            };
            if let Some(text) = text {
                reader.begin(text);
            }
            let is_read = reader.go(&is_done);
            left -= steps - reader.steps;
            if is_read.is_some() {
                found = Some(reader.owners);
                break;
            }
        }
        self.steps -= most - left;
        found
    }
}

impl Reader<'_> {
    fn go(&mut self, is_done: &impl Fn(&State) -> bool) -> Option<()> {
        while !is_done(&self.state) {
            self.steps = self.steps.checked_sub(1)?;
            if self.added.uses.get(self.state.at) == Some(&Use::Counted) {
                self.state.at += 1;
                continue;
            }
            // Another text may begin here, whether the one around it could go on or not.
            let letter = self.added.letters.get(self.state.at);
            if letter.is_some_and(|letter| !self.texts.that_begin_with(*letter).is_empty()) {
                self.steps = self.steps.checked_sub(STEPS_FOR_A_WAY)?;
                self.ways.push((self.state.clone(), 0));
            }
            if !self.go_on() {
                self.go_another_way()?;
            }
        }
        Some(())
    }

    /// Takes the letter for the text that it is in the middle of.
    fn go_on(&mut self) -> bool {
        let Some(level) = self.state.levels.last_mut() else {
            return false;
        };
        let letter = self.added.letters.get(self.state.at).copied();
        let is_free = self.added.uses.get(self.state.at) == Some(&Use::Free);
        if !is_free || self.texts.letter(*level) != letter {
            return false;
        }
        level.1 += 1;
        let (text, _) = *level;
        self.own(text);
        true
    }

    /// Takes the letter as the first one of this text.
    fn begin(&mut self, text: usize) {
        self.state.levels.push((text, 1));
        self.begun.push(text);
        self.state.begun += 1;
        self.own(text);
    }

    fn own(&mut self, text: usize) {
        self.owners.push((self.state.at, text));
        self.state.owned += 1;
        self.state.at += 1;
        let is_complete = |level: &mut (usize, usize)| self.texts.letter(*level).is_none();
        self.state.levels.pop_if(is_complete);
    }

    /// Goes back to where another text can begin that was not tried there.
    fn go_another_way(&mut self) -> Option<()> {
        loop {
            self.steps = self.steps.checked_sub(STEPS_FOR_A_WAY)?;
            let (state, tried) = self.ways.last()?;
            let (state, tried) = (state.clone(), *tried);
            self.owners.truncate(state.owned);
            self.begun.truncate(state.begun);
            self.state = state;
            let Some((text, tried)) = self.next_text(tried)? else {
                self.ways.pop();
                continue;
            };
            if let Some(way) = self.ways.last_mut() {
                way.1 = tried;
            }
            self.begin(text);
            return Some(());
        }
    }

    /// The next text that can begin here, and how many were tried with it. `None` outside when all of this
    /// has taken too long.
    fn next_text(&mut self, tried: usize) -> Option<Option<(usize, usize)>> {
        let at = self.state.at;
        let is_free = self.added.uses.get(at) == Some(&Use::Free);
        let letter = self.added.letters.get(at).filter(|_| is_free);
        let is_enough =
            self.begun.len() >= self.most_texts || self.state.levels.len() >= MOST_LEVELS;
        let Some(letter) = letter.filter(|_| !is_enough) else {
            return Some(None);
        };
        let clock = self.added.clock_of(at);
        // What is typed into a text is newer, and mostly short. Where none has begun, it can be any.
        let around = self.state.levels.last();
        let around = around.and_then(|(text, _)| self.texts.pieces.get(*text));
        let after = around.map(Piece::first);
        let texts = self.texts.that_begin_with(*letter);
        for tried in tried..texts.len() {
            self.steps = self.steps.checked_sub(1)?;
            let index = if after.is_some() {
                texts.len() - 1 - tried
            } else {
                tried
            };
            let same = texts.get(index).map(Vec::as_slice).unwrap_or_default();
            let can_be = |text: &&usize| {
                let piece = self.texts.pieces.get(**text);
                let is_older = piece.is_some_and(|piece| {
                    piece.last() < clock && after.is_none_or(|after| piece.first() > after)
                });
                is_older && !self.begun.contains(text)
            };
            // One that was found already is the reason only if there is no other.
            let mut looked = 0;
            let mut closed = None;
            let open = same.iter().find(|text| {
                looked += 1;
                let can_be = can_be(text);
                let is_open = self.texts.is_open(**text);
                closed = closed.or((can_be && !is_open).then_some(*text));
                can_be && is_open
            });
            let text = open.or(closed);
            // Each of them is compared with those that have begun.
            self.steps = self
                .steps
                .checked_sub(looked * (1 + self.begun.len() / 8))?;
            if let Some(text) = text {
                return Some(Some((*text, tried + 1)));
            }
        }
        Some(None)
    }
}
