//! What the pages of one segment have to say to a query.

use std::sync::Arc;

use tantivy::{DocId, Term as IndexTerm};
use zettel_api::UserId;
use zettel_find::{Alternative, Form, Likeness, Proof, Stage, Step, Term, TermSet, strength};

use crate::docs::{Docs, in_most};
use crate::forms::{Inside, Proofs, Shares, Times};
use crate::matches::Elsewhere;
use crate::runs::runs;
use crate::schema::whole_name;
use crate::segment::{Part, Segment};
use crate::tree::Heard;
use crate::view::ReadableView;
use crate::wanted::{LookIn, Within};

/// The answers to all terms of a step.
#[derive(Debug)]
pub(crate) struct Answers {
    /// The pages that have enough of the terms, and nothing that is excluded. This is known of all pages
    /// before any is left out for its score. Otherwise pages that are ruled out later could take the places
    /// of those that are meant.
    pub(crate) docs: Docs,
    /// In the order of the terms.
    pub(crate) terms: Vec<TermAnswers>,
    /// The pages that have several of the typed words side by side.
    pub(crate) runs: Shares,
    pub(crate) look_in: LookIn,
}

/// The answers to one term.
#[derive(Debug)]
pub(crate) struct TermAnswers {
    /// The pages with a word in a title that answers the typed one, with the best one.
    pub(crate) words: Arc<Proofs>,
    /// What stands for the term in titles, and of how many words it is made.
    pub(crate) in_titles: Vec<(Arc<Times>, Proof, usize)>,
    /// The same anywhere, titles included. Without the number of words, which only matters in titles.
    pub(crate) in_texts: Vec<InTexts>,
    /// Pages by somebody of that name.
    pub(crate) by_person: Docs,
    /// Pages below one whose title has the term.
    pub(crate) above: Docs,
}

/// Where one alternative of a term is in the texts.
#[derive(Debug)]
pub(crate) struct InTexts {
    pub(crate) all: Arc<Times>,
    /// How often of these it is in a heading, in the name of a tag, and in a comment. Few pages have any.
    pub(crate) special: [Arc<Times>; 3],
    pub(crate) proof: Proof,
}

/// Which pages count.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Counts {
    /// All that have something for enough of the words.
    Any,
    /// Those that certainly have what was typed.
    Sure,
}

/// What each segment has to say to a step.
pub(crate) fn answers(
    view: &ReadableView,
    within: &[Within],
    step: &Step,
    (look_in, counts): (LookIn, Counts),
) -> tantivy::Result<Vec<Answers>> {
    let mut of_all = Vec::new();
    for segment in &view.segments {
        of_all.push(term_answers(view, segment, step, look_in)?);
    }
    hear_from_above(view, &mut of_all, step);
    let segments = view.segments.iter().zip(within).zip(of_all);
    let answers = segments.map(|((segment, within), terms)| {
        Answers::new(
            view,
            (segment, &within.docs),
            terms,
            step,
            (look_in, counts),
        )
    });
    answers.collect()
}

fn term_answers(
    view: &ReadableView,
    segment: &Segment,
    step: &Step,
    look_in: LookIn,
) -> tantivy::Result<Vec<TermAnswers>> {
    let terms = &step.terms.terms;
    let has_others = terms.len() > 1;
    let answers = terms.iter().map(|term| {
        // A name alone asks for pages about that person.
        let people = if has_others {
            view.people.meant_by(term)
        } else {
            Vec::new()
        };
        match step.stage {
            Stage::Title => TermAnswers::called(view, segment, term),
            Stage::InTitle
            | Stage::Typed
            | Stage::InParts
            | Stage::Inside
            | Stage::Respelled
            | Stage::SomeMissing => {
                TermAnswers::new(view, segment, (term, step.terms.likeness), &people, look_in)
            }
        }
    });
    answers.collect()
}

/// Tells each page that has one of several terms which of them the titles above it have.
fn hear_from_above(view: &ReadableView, of_all: &mut [Vec<TermAnswers>], step: &Step) {
    let asks_above = match step.stage {
        Stage::Title | Stage::InTitle => false,
        Stage::Typed | Stage::InParts | Stage::Inside | Stage::Respelled | Stage::SomeMissing => {
            step.terms.required().count() > 1
        }
    };
    if !asks_above {
        return;
    }
    let mut heard = Heard::new(&view.tree, &view.segments);
    let mut is_any = false;
    for (segment, answers) in view.segments.iter().zip(&*of_all) {
        for (number, answers) in required(answers, step) {
            answers.each_sure_title(|doc| {
                is_any = true;
                heard.hear(segment, doc, number);
            });
        }
    }
    if !is_any {
        return;
    }
    for (segment, answers) in view.segments.iter().zip(of_all) {
        let mut own = segment.no_docs();
        for answers in answers.iter() {
            own.join(&answers.docs(Counts::Any));
        }
        for doc in own.iter() {
            let above = heard.above(segment, doc);
            let has = answers.iter_mut().enumerate();
            let has = has.filter(|(number, _)| above.has(*number));
            has.for_each(|(_, answers)| answers.above.insert(doc));
        }
    }
}

/// The answers to the terms that a page has to have, with the number of each.
fn required<'a>(
    answers: &'a [TermAnswers],
    step: &'a Step,
) -> impl Iterator<Item = (usize, &'a TermAnswers)> {
    let terms = answers.iter().zip(&step.terms.terms).enumerate();
    let required = terms.filter(|(_, (_, term))| term.is_required());
    required.map(|(number, (answers, _))| (number, answers))
}

impl Answers {
    fn new(
        view: &ReadableView,
        (segment, within): (&Segment, &Docs),
        answers: Vec<TermAnswers>,
        step: &Step,
        (look_in, counts): (LookIn, Counts),
    ) -> tantivy::Result<Self> {
        let mut own = segment.no_docs();
        let mut sets = Vec::new();
        for (_, answers) in required(&answers, step) {
            let mut docs = answers.docs(counts);
            own.join(&docs);
            docs.join(&answers.above);
            sets.push(docs);
        }
        let missing = sets.len().saturating_sub(step.least());
        let mut docs = in_most(&sets, missing, within);
        // A page that has nothing of it itself is not found by the pages above it.
        docs.keep(&own);
        for form in &step.terms.excluded {
            for (doc, _) in anywhere(view, segment, (form, Inside::Not), look_in)?.iter() {
                docs.remove(*doc);
            }
        }
        let runs = match (&step.wording, look_in) {
            (Some(wording), LookIn::Everything | LookIn::AllButComments) => {
                runs(view, segment, wording, &docs)?
            }
            (Some(_), LookIn::Titles) | (None, _) => Shares::new(),
        };
        Ok(Self {
            docs,
            terms: answers,
            runs,
            look_in,
        })
    }

    /// Whether any page certainly has the term with this number.
    pub(crate) fn has_surely(&self, number: usize) -> bool {
        let answers = self.terms.get(number);
        answers.is_some_and(|answers| !answers.docs(Counts::Sure).is_empty())
    }

    /// Where else than in names and text a page has anything of the query.
    pub(crate) fn elsewhere(&self, doc: DocId) -> Elsewhere {
        let is_in = |times: &Arc<Times>| times.binary_search_by_key(&doc, |(doc, _)| *doc).is_ok();
        let mut found = Elsewhere::default();
        for answers in &self.terms {
            for in_texts in &answers.in_texts {
                let [headings, tags, comments] = &in_texts.special;
                found.in_heading |= is_in(headings);
                found.in_tag |= is_in(tags);
                found.in_comment |= is_in(comments);
            }
            found.by_person |= answers.by_person.has(doc);
        }
        found
    }

    /// The terms that a page has but not in its text: in its title or another name, in the title of a page above it, or as
    /// the name of whoever made it.
    pub(crate) fn outside_text(&self, doc: DocId) -> TermSet {
        let mut found = self.above(doc);
        for (number, answers) in self.terms.iter().enumerate() {
            let is_word = answers
                .words
                .binary_search_by_key(&doc, |(doc, _)| *doc)
                .is_ok();
            let is_in = |(times, ..): &(Arc<Times>, Proof, usize)| {
                times.binary_search_by_key(&doc, |(doc, _)| *doc).is_ok()
            };
            if is_word || answers.by_person.has(doc) || answers.in_titles.iter().any(is_in) {
                found.insert(number);
            }
        }
        found
    }

    /// The terms that only the pages above a page have, or that they have as well.
    pub(crate) fn above(&self, doc: DocId) -> TermSet {
        let mut above = TermSet::NONE;
        for (number, answers) in self.terms.iter().enumerate() {
            if answers.above.has(doc) {
                above.insert(number);
            }
        }
        above
    }
}

/// Whether the words inside names count for a term.
pub(crate) fn inside(term: &Term) -> Inside {
    if term.typed.is_some() {
        Inside::Counts
    } else {
        Inside::Not
    }
}

impl InTexts {
    fn new(
        view: &ReadableView,
        segment: &Segment,
        (alternative, inside): (&Alternative, Inside),
        look_in: LookIn,
    ) -> tantivy::Result<Option<Self>> {
        if look_in == LookIn::Titles {
            return Ok(None);
        }
        let times = |part| view.times(segment, part, &alternative.form, inside);
        let all = anywhere(view, segment, (&alternative.form, inside), look_in)?;
        // Also where this segment has none: how much work a search is must not say how the pages are spread over them.
        let mut special = [
            times(Part::Headings)?,
            times(Part::Tags)?,
            times(Part::Comments)?,
        ];
        if look_in == LookIn::AllButComments {
            let [.., comments] = &mut special;
            *comments = Arc::default();
        }
        Ok(Some(Self {
            all,
            special,
            proof: alternative.proof,
        }))
    }

    /// Passes on how strong it is on each page in a range of places of [`Self::all`].
    pub(crate) fn each(&self, all: &[(DocId, u32)], mut visit: impl FnMut(DocId, Proof)) {
        let first = all.first().map_or(0, |(doc, _)| *doc);
        let mut special = self.special.each_ref().map(|times| {
            let from = times.partition_point(|(doc, _)| *doc < first);
            times.get(from..).unwrap_or_default()
        });
        for (doc, times) in all {
            let [headings, tags, comments] = special.each_mut().map(|left| next_of(left, *doc));
            let times = zettel_find::Times {
                all: *times,
                headings,
                tags,
                comments,
            };
            if let Some(proof) = strength(times, self.proof) {
                visit(*doc, proof);
            }
        }
    }

    /// How strong it is on one page.
    pub(crate) fn on(&self, doc: DocId) -> Option<Proof> {
        let at = self.all.binary_search_by_key(&doc, |(doc, _)| *doc).ok()?;
        let mut found = None;
        self.each(self.all.get(at..=at)?, |_, proof| found = Some(proof));
        found
    }
}

/// The pages that have a form anywhere, as far as whoever asks may be told: for some it is not said that a comment has it.
pub(crate) fn anywhere(
    view: &ReadableView,
    segment: &Segment,
    (form, inside): (&Form, Inside),
    look_in: LookIn,
) -> tantivy::Result<Arc<Times>> {
    let all = view.times(segment, Part::Text, form, inside)?;
    match look_in {
        LookIn::Everything | LookIn::Titles => Ok(all),
        LookIn::AllButComments => {
            let comments = view.times(segment, Part::Comments, form, inside)?;
            Ok(Arc::new(less(&all, &comments)))
        }
    }
}

/// The pages of a list that are left if those of another are taken away as often as they are there.
fn less(all: &[(DocId, u32)], mut without: &[(DocId, u32)]) -> Times {
    let left = all.iter().map(|(doc, times)| {
        let taken = next_of(&mut without, *doc);
        (*doc, times.saturating_sub(taken))
    });
    left.filter(|(_, times)| *times > 0).collect()
}

/// How often something is on a page, by a list in which the pages before it are not needed any more.
fn next_of(left: &mut &[(DocId, u32)], doc: DocId) -> u32 {
    while let [(first, times), rest @ ..] = left {
        if *first > doc {
            break;
        }
        let times = if *first == doc { *times } else { 0 };
        *left = rest;
        if times > 0 {
            return times;
        }
    }
    0
}

impl TermAnswers {
    fn new(
        view: &ReadableView,
        segment: &Segment,
        (term, likeness): (&Term, Likeness),
        people: &[UserId],
        look_in: LookIn,
    ) -> tantivy::Result<Self> {
        let words = match &term.typed {
            Some(typed) => view.in_titles(segment, typed, likeness)?,
            None => Arc::default(),
        };
        let mut in_titles = Vec::new();
        let mut in_texts = Vec::new();
        for alternative in &term.alternatives {
            let Alternative { form, proof } = alternative;
            if let Some(words) = words_of(form) {
                let times = view.times(segment, Part::Title, form, Inside::Not)?;
                in_titles.push((times, *proof, words));
            }
            let looked_for = (alternative, inside(term));
            in_texts.extend(InTexts::new(view, segment, looked_for, look_in)?);
        }
        let people: Vec<_> = match look_in {
            LookIn::Everything | LookIn::AllButComments => {
                people.iter().map(|person| person.0).collect()
            }
            LookIn::Titles => Vec::new(),
        };
        Ok(Self {
            words,
            in_titles,
            in_texts,
            by_person: segment.with_any(view.fields.author, &people)?,
            above: segment.no_docs(),
        })
    }

    /// The pages that are called just what the term is, a sequence of whole words.
    fn called(view: &ReadableView, segment: &Segment, term: &Term) -> tantivy::Result<Self> {
        let mut in_titles = Vec::new();
        for Alternative { form, proof } in &term.alternatives {
            if let Form::Phrase(words) = form {
                let name = whole_name(words.iter().map(|word| word.pattern.text.as_str()));
                let name = IndexTerm::from_field_bytes(view.fields.called, &name);
                let mut docs = segment.no_docs();
                segment.add_term(&name, &mut docs)?;
                let times: Times = docs.iter().map(|doc| (doc, 1)).collect();
                in_titles.push((Arc::new(times), *proof, words.len()));
            }
        }
        Ok(Self {
            words: Arc::default(),
            in_titles,
            in_texts: Vec::new(),
            by_person: segment.no_docs(),
            above: segment.no_docs(),
        })
    }

    /// The pages that have the term themselves.
    fn docs(&self, counts: Counts) -> Docs {
        let is_counted = |proof: Proof| match counts {
            Counts::Any => true,
            Counts::Sure => proof.evidence().is_sure(),
        };
        let mut docs = self.by_person.clone();
        let words = self.words.iter().filter(|(_, proof)| is_counted(*proof));
        words.for_each(|(doc, _)| docs.insert(*doc));
        let in_titles = self
            .in_titles
            .iter()
            .map(|(times, proof, _)| (times, *proof));
        let in_texts = self.in_texts.iter().map(|it| (&it.all, it.proof));
        for (times, _) in in_titles
            .chain(in_texts)
            .filter(|(_, proof)| is_counted(*proof))
        {
            times.iter().for_each(|(doc, _)| docs.insert(*doc));
        }
        docs
    }

    /// Passes on the pages whose title certainly has the term.
    fn each_sure_title(&self, mut visit: impl FnMut(DocId)) {
        let is_sure = |proof: &Proof| proof.evidence().is_sure();
        let words = self.words.iter().filter(|(_, proof)| is_sure(proof));
        words.for_each(|(doc, _)| visit(*doc));
        let in_titles = self.in_titles.iter().filter(|(_, proof, _)| is_sure(proof));
        in_titles.for_each(|(times, ..)| times.iter().for_each(|(doc, _)| visit(*doc)));
    }
}

/// How many words of a title a form is. `None` if it is not looked for there: whether a word of a title is
/// another form of what was typed is for [`zettel_find::quality`] to say.
fn words_of(form: &Form) -> Option<usize> {
    match form {
        Form::Word(_) => Some(1),
        Form::Stem(_) | Form::Akin(_) => None,
        Form::Initials(text) => Some(text.chars().count()),
        Form::Phrase(words) => Some(words.len()),
        Form::All(words) => Some(words.len()),
    }
}
