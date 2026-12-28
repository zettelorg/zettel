//! Reads what a page has inserted as texts that were typed into each other.
//!
//! Somebody types one letter into a sentence that is lost, before they hear of that. Then two texts are
//! lost, and their page puts both back as what it is by now: one sentence with a letter more. The letter
//! alone could be found anywhere in there, and would take one of the sentence. So this goes from one
//! letter to the next, and each is the next one of the text that it is in, or the first one of another
//! text that begins there. That one has to end before the text around it goes on.
//!
//! A letter that is neither is one of no text. Somebody may have deleted a word of the sentence on purpose
//! since, and the page puts back what it saw, with that word: there is no note of it any more. So many letters
//! may be passed over as were named without a note, and only where no text explains the letter.

use std::collections::HashMap;
use std::ops::Range;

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
    /// How many letters the longest of them has, the two longest together, and so on.
    longest: Vec<usize>,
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
        let mut longest: Vec<_> = pieces.iter().map(|piece| piece.letters.len()).collect();
        longest.sort_unstable_by_key(|letters| std::cmp::Reverse(*letters));
        let mut together = 0;
        for letters in &mut longest {
            together += *letters;
            *letters = together;
        }
        let is_open = vec![true; pieces.len()];
        Self {
            pieces,
            by_first,
            longest,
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

    /// How few of the texts have so many letters together. `None` if all of them have fewer.
    fn fewest_with(&self, letters: usize) -> Option<usize> {
        let fewer = self.longest.partition_point(|together| *together < letters);
        (fewer < self.longest.len()).then_some(fewer + 1)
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
    /// How many UTF-16 units are of no text, and how many of those are between the letters of a text.
    passed: usize,
    inside: usize,
    /// How many letters the texts that have begun still lack.
    wanted: usize,
}

/// Each letter of a text that was read, with the text that it is of.
pub(super) type Owners = Vec<(usize, usize)>;

/// What some letters were read as.
pub(super) struct Reading {
    pub(super) owners: Owners,
    /// How many UTF-16 units are of no text.
    pub(super) passed: usize,
    /// How many of those are between the letters of a text. The others stand before it or behind it, where
    /// anything may stand.
    pub(super) inside: usize,
}

/// What is read.
enum Whole {
    /// All the letters of a part, of which so many units at most are of no text.
    Part {
        places: Range<usize>,
        most_passed: usize,
    },
    /// A text from its first letter, which is here, with others in the middle of it.
    Text { text: usize, start: usize },
}

impl Whole {
    fn start(&self) -> usize {
        match self {
            Self::Part { places, .. } => places.start,
            Self::Text { start, .. } => *start,
        }
    }

    fn is_read(&self, state: &State) -> bool {
        match self {
            Self::Part { places, .. } => state.at == places.end && state.levels.is_empty(),
            Self::Text { .. } => state.levels.is_empty(),
        }
    }
}

struct Reader<'a> {
    added: &'a Added,
    texts: &'a Texts<'a>,
    /// Where the letters end that are read.
    end: usize,
    most_texts: usize,
    most_passed: usize,
    state: State,
    owners: Owners,
    begun: Vec<usize>,
    /// Where something else could have been read, and how many texts were tried there as beginning.
    ways: Vec<(State, usize)>,
    steps: usize,
}

impl Added {
    /// The letters of a part, if all of it is named texts, in each other or one after the other, and so many
    /// units of no text at most.
    pub(super) fn read_part(
        &mut self,
        part: usize,
        texts: &Texts<'_>,
        most_passed: usize,
    ) -> Option<Reading> {
        let places = self.places_of(part);
        let uses = self.uses.get(places.clone()).unwrap_or_default();
        if places.is_empty() || uses.iter().any(|is_for| *is_for != Use::Free) {
            return None;
        }
        let whole = Whole::Part {
            places,
            most_passed,
        };
        self.read(&whole, texts)
    }

    /// A part as read with as few units of no text as it takes, of as many as may be passed over at all. The
    /// first reading that is found can have more: one text and letters of none are tried before two texts. So
    /// it is read again with fewer, until there is no such reading.
    pub(super) fn read_with_fewest(&mut self, part: usize, texts: &Texts<'_>) -> Option<Reading> {
        let mut fewest = self.read_part(part, texts, self.unknown)?;
        // Without any, it was read before.
        while let Some(fewer) = fewest.passed.checked_sub(1).filter(|fewer| *fewer > 0) {
            let Some(reading) = self.read_part(part, texts, fewer) else {
                break;
            };
            fewest = reading;
        }
        Some(fewest)
    }

    /// The last place where this text is, with others in the middle of it.
    pub(super) fn find_woven(&mut self, text: usize, texts: &Texts<'_>) -> Option<Reading> {
        let piece = texts.pieces.get(text)?;
        let first = piece.letters.first()?;
        for start in (self.after(piece.last())..self.letters.len()).rev() {
            self.steps = self.steps.checked_sub(1)?;
            if self.letters.get(start) != Some(first) || self.uses.get(start) != Some(&Use::Free) {
                continue;
            }
            let found = self.read(&Whole::Text { text, start }, texts);
            if found.is_some() {
                return found;
            }
        }
        None
    }

    fn read(&mut self, whole: &Whole, texts: &Texts<'_>) -> Option<Reading> {
        let (letters, end, most_passed) = match whole {
            Whole::Part {
                places,
                most_passed,
            } => (places.len(), places.end, *most_passed),
            Whole::Text { text, .. } => {
                let piece = texts.pieces.get(*text)?;
                (piece.letters.len(), self.letters.len(), 0)
            }
        };
        // All letters but those that are passed over are of texts. Fewer texts than have so many letters
        // together are not tried: with letters to pass over, each wrong try goes a long way.
        let fewest_texts = match most_passed {
            0 => 1,
            most_passed => texts.fewest_with(letters.saturating_sub(most_passed))?,
        };
        let most = letters
            .saturating_add(64)
            .saturating_mul(MOST_TIMES)
            .min(self.steps);
        let mut left = most;
        let mut found = None;
        for texts_in_it in HOW_MANY.into_iter().filter(|texts| *texts >= fewest_texts) {
            // Not all of it, so that something is left for more texts.
            let steps = left / 3;
            let mut reader = Reader {
                added: self,
                texts,
                end,
                most_texts: texts_in_it,
                most_passed,
                state: State {
                    at: whole.start(),
                    ..State::default()
                },
                owners: Vec::new(),
                begun: Vec::new(),
                ways: Vec::new(),
                steps,
            };
            if let Whole::Text { text, .. } = whole {
                reader.begin(*text);
            }
            let is_read = reader.go(whole);
            left -= steps - reader.steps;
            if is_read.is_some() {
                found = Some(Reading {
                    owners: reader.owners,
                    passed: reader.state.passed,
                    inside: reader.state.inside,
                });
                break;
            }
        }
        self.steps -= most - left;
        found
    }
}

impl Reader<'_> {
    fn go(&mut self, whole: &Whole) -> Option<()> {
        while !whole.is_read(&self.state) {
            self.steps = self.steps.checked_sub(1)?;
            let here = self.here();
            if here.is_some_and(|(_, is_for)| is_for == Use::Counted) {
                self.state.at += 1;
                continue;
            }
            // Another text may begin here, whether the one around it could go on or not.
            let can_begin =
                here.is_some_and(|(letter, _)| !self.texts.that_begin_with(letter).is_empty());
            if can_begin {
                self.steps = self.steps.checked_sub(STEPS_FOR_A_WAY)?;
                self.ways.push((self.state.clone(), 0));
            }
            // It is of no text only if none explains it: the texts that begin here are tried before that.
            if !self.go_on() && (can_begin || !self.pass()) {
                self.go_another_way()?;
            }
        }
        Some(())
    }

    /// The letter that is read next, and what it is good for.
    fn here(&self) -> Option<(char, Use)> {
        let at = Some(self.state.at).filter(|at| *at < self.end)?;
        Some((*self.added.letters.get(at)?, *self.added.uses.get(at)?))
    }

    /// The text that the letter here is the next one of.
    fn goes_on(&self) -> Option<usize> {
        let level = self.state.levels.last()?;
        let wanted = self.texts.letter(*level)?;
        (self.here() == Some((wanted, Use::Free))).then_some(level.0)
    }

    /// Takes the letter for the text that it is in the middle of.
    fn go_on(&mut self) -> bool {
        let Some(text) = self.goes_on() else {
            return false;
        };
        if let Some(level) = self.state.levels.last_mut() {
            level.1 += 1;
        }
        self.state.wanted = self.state.wanted.saturating_sub(1);
        self.own(text);
        true
    }

    /// Takes the letter for one of no text, if there may be one more of those. Between the letters of a text
    /// there may be as many as are left of those that were named without a note.
    fn pass(&mut self) -> bool {
        let Some((letter, Use::Free)) = self.here() else {
            return false;
        };
        let passed = self.state.passed + letter.len_utf16();
        let inside = match self.state.levels.is_empty() {
            true => self.state.inside,
            false => self.state.inside + letter.len_utf16(),
        };
        if passed > self.most_passed || inside > self.added.unknown {
            return false;
        }
        self.state.passed = passed;
        self.state.inside = inside;
        self.state.at += 1;
        true
    }

    /// Takes the letter as the first one of this text.
    fn begin(&mut self, text: usize) {
        let letters = self
            .texts
            .pieces
            .get(text)
            .map_or(1, |piece| piece.letters.len());
        self.state.wanted += letters.saturating_sub(1);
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

    /// Goes back to where another text can begin that was not tried there. Where all were tried, the letter
    /// is of no text. Not if the text around it goes on with it: to pass it over and take a later one for that
    /// text is the same reading, and was tried with this one.
    fn go_another_way(&mut self) -> Option<()> {
        loop {
            self.steps = self.steps.checked_sub(STEPS_FOR_A_WAY)?;
            let (state, tried) = self.ways.last()?;
            let (state, tried) = (state.clone(), *tried);
            self.owners.truncate(state.owned);
            self.begun.truncate(state.begun);
            self.state = state;
            if let Some((text, tried)) = self.next_text(tried)? {
                if let Some(way) = self.ways.last_mut() {
                    way.1 = tried;
                }
                self.begin(text);
                return Some(());
            }
            self.ways.pop();
            if self.goes_on().is_none() && self.pass() {
                return Some(());
            }
        }
    }

    /// The next text that can begin here, and how many were tried with it. `None` outside when all of this
    /// has taken too long.
    fn next_text(&mut self, tried: usize) -> Option<Option<(usize, usize)>> {
        let at = self.state.at;
        let is_enough =
            self.begun.len() >= self.most_texts || self.state.levels.len() >= MOST_LEVELS;
        let Some((letter, Use::Free)) = self.here().filter(|_| !is_enough) else {
            return Some(None);
        };
        let clock = self.added.clock_of(at);
        // What has begun has to end in the letters that are left.
        let room = (self.end - at).saturating_sub(self.state.wanted);
        // What is typed into a text is mostly short. Where none has begun, the longest comes first.
        let is_inside = !self.state.levels.is_empty();
        let texts = self.texts.that_begin_with(letter);
        for tried in tried..texts.len() {
            self.steps = self.steps.checked_sub(1)?;
            let index = if is_inside {
                texts.len() - 1 - tried
            } else {
                tried
            };
            let same = texts.get(index).map(Vec::as_slice).unwrap_or_default();
            let can_be = |text: &&usize| {
                let piece = self.texts.pieces.get(**text);
                let is_older = piece.is_some_and(|piece| piece.last() < clock);
                let fits = piece.is_some_and(|piece| piece.letters.len() <= room);
                is_older && fits && !self.begun.contains(text)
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
