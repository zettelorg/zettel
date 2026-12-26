//! What the pages of one segment have to say to a query.

use std::sync::Arc;

use tantivy::Term as IndexTerm;
use zettel_api::UserId;
use zettel_find::{Alternative, Form, Likeness, Share, Stage, Step, Term};

use crate::docs::{Docs, in_most};
use crate::forms::{Inside, Shares, Times};
use crate::runs::runs;
use crate::schema::whole_name;
use crate::segment::{Part, Segment};
use crate::view::ReadableView;
use crate::wanted::LookIn;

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
    /// The pages with a word in a title that answers the typed one, with how well it does.
    pub(crate) words: Arc<Shares>,
    /// What stands for the term in titles, and of how many words it is made.
    pub(crate) in_titles: Vec<(Arc<Times>, Share, usize)>,
    /// The same anywhere, titles included. Without the number of words, which only matters in titles.
    pub(crate) in_texts: Vec<(Arc<Times>, Share)>,
    /// Pages by somebody of that name.
    pub(crate) by_person: Docs,
}

impl Answers {
    pub(crate) fn new(
        view: &ReadableView,
        segment: &Segment,
        within: &Docs,
        step: &Step,
        look_in: LookIn,
    ) -> tantivy::Result<Self> {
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
                | Stage::OneDropped
                | Stage::TwoDropped
                | Stage::Rarest => {
                    TermAnswers::new(view, segment, (term, step.terms.likeness), &people, look_in)
                }
            }
        });
        let answers: Vec<TermAnswers> = answers.collect::<tantivy::Result<_>>()?;

        let required = answers
            .iter()
            .zip(terms)
            .filter(|(_, term)| term.is_required());
        let sets: Vec<Docs> = required.map(|(answers, _)| answers.docs()).collect();
        let missing = sets.len().saturating_sub(step.least());
        let mut docs = in_most(&sets, missing, within);
        for form in &step.terms.excluded {
            for (doc, _) in view.times(segment, Part::Text, form, Inside::Not)?.iter() {
                docs.remove(*doc);
            }
        }
        let runs = match (&step.wording, look_in) {
            (Some(wording), LookIn::Everything) => runs(view, segment, wording, &docs)?,
            (Some(_), LookIn::Titles) | (None, _) => Shares::new(),
        };
        Ok(Self {
            docs,
            terms: answers,
            runs,
            look_in,
        })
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
        for Alternative { form, credit } in &term.alternatives {
            if let Some(words) = words_of(form) {
                let times = view.times(segment, Part::Title, form, Inside::Not)?;
                in_titles.push((times, *credit, words));
            }
            if look_in == LookIn::Everything {
                let times = view.times(segment, Part::Text, form, inside(term))?;
                in_texts.push((times, *credit));
            }
        }
        let people: Vec<_> = match look_in {
            LookIn::Everything => people.iter().map(|person| person.0).collect(),
            LookIn::Titles => Vec::new(),
        };
        Ok(Self {
            words,
            in_titles,
            in_texts,
            by_person: segment.with_any(view.fields.author, &people)?,
        })
    }

    /// The pages that are called just what the term is, a sequence of whole words.
    fn called(view: &ReadableView, segment: &Segment, term: &Term) -> tantivy::Result<Self> {
        let mut in_titles = Vec::new();
        for Alternative { form, credit } in &term.alternatives {
            if let Form::Phrase(words) = form {
                let name = whole_name(words.iter().map(|word| word.pattern.text.as_str()));
                let name = IndexTerm::from_field_bytes(view.fields.called, &name);
                let mut docs = segment.no_docs();
                segment.add_term(&name, &mut docs)?;
                let times: Times = docs.iter().map(|doc| (doc, 1)).collect();
                in_titles.push((Arc::new(times), *credit, words.len()));
            }
        }
        Ok(Self {
            words: Arc::default(),
            in_titles,
            in_texts: Vec::new(),
            by_person: segment.no_docs(),
        })
    }

    /// The pages that have the term.
    fn docs(&self) -> Docs {
        let mut docs = self.by_person.clone();
        self.words.iter().for_each(|(doc, _)| docs.insert(*doc));
        let in_titles = self.in_titles.iter().map(|(times, ..)| times);
        let in_texts = self.in_texts.iter().map(|(times, _)| times);
        for times in in_titles.chain(in_texts) {
            times.iter().for_each(|(doc, _)| docs.insert(*doc));
        }
        docs
    }
}

/// How many words of a title a form is. `None` if it is not looked for there: whether a word of a title is
/// another form of what was typed is for [`zettel_find::quality`] to say.
fn words_of(form: &Form) -> Option<usize> {
    match form {
        Form::Word(_) => Some(1),
        Form::Stem(_) => None,
        Form::Phrase(words) => Some(words.len()),
        Form::All(words) => Some(words.len()),
    }
}
