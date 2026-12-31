//! Finding a query in a text, by the same rules as the index finds pages.

use std::collections::{HashMap, HashSet};
use std::ops::{ControlFlow, Range};

use super::kin::kin;
use super::lexeme::Lexeme;
use super::query::{Operand, Phrase, Step};
use super::stem::{inflected, stem, stem_initial};
use super::token::{Group, Token, TokenKind, groups};

/// One place where a phrase occurs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Match {
    /// Bytes of the text.
    pub(super) range: Range<usize>,
    /// Index of the phrase among those the matcher was made for.
    pub(super) phrase: usize,
}

/// The words of all phrases, indexed so that the cost of a token hardly depends on how many there
/// are.
#[derive(Debug, Default)]
pub(super) struct Matcher<'q> {
    sequences: Vec<Sequence<'q>>,
    words: Wanted<'q>,
    /// Words wanted inside `camelCase` names.
    parts: Wanted<'q>,
    stems: HashMap<&'q str, Vec<Target>>,
    stem_initials: HashSet<char>,
    kin: HashMap<&'q str, Vec<Target>>,
}

/// Texts of one kind to look for.
#[derive(Debug, Default)]
struct Wanted<'q> {
    whole: HashMap<&'q str, Vec<Target>>,
    prefixes: Vec<(&'q str, Target)>,
}

/// One way to match a phrase.
#[derive(Debug)]
struct Sequence<'q> {
    phrase: usize,
    steps: &'q [Step],
}

/// A step of a sequence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
struct Target {
    sequence: usize,
    step: usize,
}

/// A step matched by a token, and the bytes it matched with.
type Hit = (Target, Range<usize>);

impl<'q> Matcher<'q> {
    pub(super) fn new(phrases: impl IntoIterator<Item = &'q Phrase>) -> Self {
        let mut matcher = Self::default();
        for (phrase, wanted) in phrases.into_iter().enumerate() {
            let joined = wanted.joined.as_ref().map(std::slice::from_ref);
            for steps in [Some(wanted.steps.as_slice()), joined]
                .into_iter()
                .flatten()
            {
                matcher.add(Sequence { phrase, steps });
            }
        }
        matcher
    }

    fn add(&mut self, sequence: Sequence<'q>) {
        for (step, wanted) in sequence.steps.iter().enumerate() {
            let target = Target {
                sequence: self.sequences.len(),
                step,
            };
            for operand in &wanted.operands {
                self.add_operand(operand, target);
            }
        }
        self.sequences.push(sequence);
    }

    fn add_operand(&mut self, operand: &'q Operand, target: Target) {
        match operand {
            Operand::Whole(Lexeme::Exact(word)) => self.words.add_whole(word, target),
            Operand::Whole(Lexeme::Part(part)) => self.parts.add_whole(part, target),
            Operand::Whole(Lexeme::Stem(stem) | Lexeme::Form(stem))
            | Operand::Prefix(Lexeme::Stem(stem) | Lexeme::Form(stem)) => {
                self.stem_initials.extend(stem.chars().next());
                self.stems.entry(stem).or_default().push(target);
            }
            Operand::Whole(Lexeme::Kin(kin)) | Operand::Prefix(Lexeme::Kin(kin)) => {
                self.stem_initials.extend(kin.chars().next());
                self.kin.entry(kin).or_default().push(target);
            }
            // A query never asks for one.
            Operand::Whole(Lexeme::Initials(_) | Lexeme::Option(_))
            | Operand::Prefix(Lexeme::Initials(_) | Lexeme::Option(_)) => {}
            Operand::Prefix(Lexeme::Exact(word)) => self.words.prefixes.push((word, target)),
            Operand::Prefix(Lexeme::Part(part)) => self.parts.prefixes.push((part, target)),
        }
    }

    /// Reads `blocks`, each given with the offset of its text and whether a phrase may go on into it from the one before,
    /// and passes on what matches in each group of tokens, together with the offset where that group starts.
    pub(super) fn scan<'t>(
        &self,
        blocks: impl IntoIterator<Item = (usize, bool, &'t str)>,
        mut visit: impl FnMut(usize, &[Match]) -> ControlFlow<()>,
    ) {
        let mut matches = Vec::new();
        let mut progress = Progress::default();
        for (base, goes_on, text) in blocks {
            if !goes_on {
                progress = Progress::default();
            }
            for group in groups(text) {
                let start = group.tokens.first().map_or(0, |token| token.range.start);
                matches.clear();
                self.scan_group(&group, (base, &mut progress), &mut matches);
                if visit(base + start, &matches).is_break() {
                    return;
                }
            }
        }
    }

    fn scan_group(
        &self,
        group: &Group,
        (base, progress): (usize, &mut Progress),
        matches: &mut Vec<Match>,
    ) {
        let mut joined = group.joined.as_ref();
        for token in &group.tokens {
            let mut hits = Vec::new();
            self.find_token(token, &mut hits);
            if let Some(joined) = joined.take() {
                self.find_word(&self.words, &joined.text, &joined.range, &mut hits);
            }
            // A token matches a step once, even if it does so in several ways.
            hits.sort_by_key(|(target, _)| *target);
            hits.dedup_by_key(|(target, _)| *target);
            for (target, range) in hits {
                let range = base + range.start..base + range.end;
                matches.extend(self.advance(target, range, progress));
            }
            progress.position += 1;
        }
    }

    fn find_token(&self, token: &Token, hits: &mut Vec<Hit>) {
        match token.kind {
            TokenKind::Word => {
                self.find_word(&self.words, &token.text, &token.range, hits);
                for part in &token.parts {
                    self.find_word(&self.parts, part, &token.range, hits);
                }
            }
            TokenKind::Pair(_) => {
                hits.extend(self.words.equal_to(&token.text, &token.range));
                let prefixes = self.words.prefixes_of(&token.text);
                hits.extend(prefixes.map(|(prefix, target)| (target, token.range_of(prefix))));
            }
            TokenKind::Last => hits.extend(self.words.matching(&token.text, &token.range)),
        }
    }

    fn find_word(&self, among: &Wanted<'q>, word: &str, range: &Range<usize>, hits: &mut Vec<Hit>) {
        hits.extend(among.matching(word, range));
        let may_match = stem_initial(word).is_none_or(|c| self.stem_initials.contains(&c));
        if (self.stems.is_empty() && self.kin.is_empty()) || !may_match {
            return;
        }
        // The same names that the index has for a word.
        let [form, stem] = [inflected(word), stem(word)];
        let is_plain = std::ptr::eq(among, &self.words);
        let kin = is_plain.then(|| kin(word)).flatten();
        for root in [&form, &stem].into_iter().flatten() {
            hits.extend(targets(&self.stems, root, range));
        }
        for root in [&form, &stem, &kin]
            .into_iter()
            .flatten()
            .filter(|_| is_plain)
        {
            hits.extend(targets(&self.kin, root, range));
        }
    }

    /// Records that a step matched. Returns the match if that completes its sequence.
    fn advance(
        &self,
        target: Target,
        range: Range<usize>,
        progress: &mut Progress,
    ) -> Option<Match> {
        let sequence = self.sequences.get(target.sequence)?;
        let step = sequence.steps.get(target.step)?;
        let start = match target.step {
            0 => range.start,
            _ => progress.expected.remove(&(target, progress.position))?,
        };
        let Some(next) = sequence.steps.get(target.step + 1) else {
            return Some(Match {
                range: start..range.end,
                phrase: sequence.phrase,
            });
        };
        let next_target = Target {
            step: target.step + 1,
            ..target
        };
        let next_position = progress.position + next.offset - step.offset;
        progress
            .expected
            .insert((next_target, next_position), start);
        None
    }
}

impl<'q> Wanted<'q> {
    fn add_whole(&mut self, text: &'q str, target: Target) {
        self.whole.entry(text).or_default().push(target);
    }

    fn matching(&self, text: &str, range: &Range<usize>) -> impl Iterator<Item = Hit> {
        let prefixes = self.prefixes_of(text);
        self.equal_to(text, range)
            .chain(prefixes.map(|(_, target)| (target, range.clone())))
    }

    fn equal_to(&self, text: &str, range: &Range<usize>) -> impl Iterator<Item = Hit> {
        targets(&self.whole, text, range)
    }

    fn prefixes_of(&self, text: &str) -> impl Iterator<Item = (&'q str, Target)> {
        self.prefixes
            .iter()
            .copied()
            .filter(move |(prefix, _)| text.starts_with(prefix))
    }
}

fn targets(
    index: &HashMap<&str, Vec<Target>>,
    word: &str,
    range: &Range<usize>,
) -> impl Iterator<Item = Hit> {
    let targets = index.get(word).into_iter().flatten();
    targets.map(|target| (*target, range.clone()))
}

/// How far the sequences have come in blocks of which each goes on from the one before.
#[derive(Debug, Default)]
struct Progress {
    position: usize,
    /// The steps that would continue a sequence, by the position they must have, with the offset
    /// where the sequence started.
    expected: HashMap<(Target, usize), usize>,
}
