//! Dates: "14 march 2026", "March 14" and `2026-03-14` find each other.

use zettel_text::{QueryTerm, Quoting, WordEnd};

use crate::constants::{DATE_IN_PART, DECADES};
use crate::evidence::{Evidence, Proof};
use crate::quality::is_number;
use crate::terms::{Alternative, Form, Term};
use crate::vocabulary::Vocabulary;

/// The names of the months, folded, in English, German, French, Spanish and Russian (where a date has
/// the genitive). The first three letters of each count as well.
const MONTHS: [&[&str]; 12] = [
    &["january", "januar", "janvier", "enero", "января"],
    &["february", "februar", "fevrier", "febrero", "февраля"],
    &["march", "marz", "mars", "marzo", "марта"],
    &["april", "avril", "abril", "апреля"],
    &["may", "mai", "mayo", "мая"],
    &["june", "juni", "juin", "junio", "июня"],
    &["july", "juli", "juillet", "julio", "июля"],
    &["august", "aout", "agosto", "августа"],
    &["september", "septembre", "septiembre", "сентября"],
    &["october", "oktober", "octobre", "octubre", "октября"],
    &["november", "novembre", "noviembre", "ноября"],
    &["december", "dezember", "decembre", "diciembre", "декабря"],
];

#[derive(Debug, Clone, PartialEq, Eq)]
struct Date {
    day: u8,
    month: Month,
    year: Option<String>,
}

/// What somebody says of a time.
#[derive(Debug, Clone, PartialEq, Eq)]
enum When {
    Day(Date),
    /// Any day of a month of a year.
    Month(String, Month),
}

/// The place of a month in [`MONTHS`], from 1 to 12.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Month(u8);

impl Month {
    fn new(number: u8) -> Option<Self> {
        (1..=12).contains(&number).then_some(Self(number))
    }

    fn named(word: &str) -> Option<Self> {
        let is_short = word.chars().count() == 3;
        let is_name = |name: &&str| *name == word || (is_short && name.starts_with(word));
        let is_month = |(_, names): &(u8, &&[&str])| names.iter().any(is_name);
        (1..)
            .zip(&MONTHS)
            .find(is_month)
            .map(|(number, _)| Self(number))
    }

    fn names(self) -> &'static [&'static str] {
        MONTHS
            .get(usize::from(self.0) - 1)
            .copied()
            .unwrap_or_default()
    }

    /// Every way to write a day of this month in this year.
    fn spellings(self, year: &str) -> Vec<Alternative> {
        let month = format!("{:02}", self.0);
        let names = self.names().iter();
        let named = names.map(|name| Alternative::phrase(&[name, year], Proof::FULL));
        // `07.06.2026` has the two side by side as well.
        let day_first = Alternative::phrase(&[&month, year], Proof::FULL);
        let iso = Alternative::word(format!("{year}.{month}."), WordEnd::Open, Proof::FULL);
        named.chain([day_first, iso]).collect()
    }
}

impl When {
    /// Lets a term also mean this date.
    fn offer_to(&self, term: &mut Term, words: &dyn Vocabulary) {
        let (spellings, has_year) = match self {
            Self::Day(date) => (date.spellings(words), date.year.is_some()),
            Self::Month(year, month) => (month.spellings(year), true),
        };
        if !has_year {
            // Two numbers side by side are also the end of another date: 05 and 11 in `2022-05-11`.
            let is_phrase = |form: &Form| matches!(form, Form::Phrase(_));
            term.alternatives
                .retain(|alternative| !is_phrase(&alternative.form));
        }
        for spelling in spellings {
            term.offer(spelling);
        }
    }
}

/// Lets the terms that make up a date also mean its other spellings. Optional words between them, as
/// in "14th of March", are no obstacle. `text` is all that was typed.
pub(crate) fn add(terms: &mut [Term], typed: &[QueryTerm], text: &str, words: &dyn Vocabulary) {
    let required = terms
        .iter_mut()
        .zip(typed)
        .filter(|(term, _)| term.is_required());
    let (mut terms, typed): (Vec<&mut Term>, Vec<&QueryTerm>) = required.unzip();
    let mut start = 0;
    while let Some(rest) = typed.get(start..).filter(|rest| !rest.is_empty()) {
        let Some((dates, length)) = read(rest, text) else {
            start += 1;
            continue;
        };
        for term in terms.iter_mut().skip(start).take(length) {
            dates.iter().for_each(|date| date.offer_to(term, words));
        }
        start += length;
    }
}

/// The date at the beginning of `typed`, and how many terms it takes. There are two if nobody can tell which: `05/02/2026`
/// is a day in May for some and one in February for others.
fn read(typed: &[&QueryTerm], text: &str) -> Option<(Vec<When>, usize)> {
    let first = typed.first()?;
    if first.quoting == Quoting::Plain
        && let [a, b] = first.words.as_slice()
    {
        let [a, b] = [a, b].map(|word| word.pattern.text.as_str());
        let day = day_and_month(a, b, text).map(When::Day);
        return Some((vec![day.or_else(|| year_and_month(a, b, text))?], 1));
    }
    if first.quoting == Quoting::Plain
        && let [a, b, c] = first.words.as_slice()
    {
        let [a, b, c] = [a, b, c].map(|word| word.pattern.text.as_str());
        // With slashes the month comes first in America, and last in most of the world.
        let has_slashes = || text.contains(&format!("{a}/{b}/{c}"));
        let month_first = has_slashes().then(|| day_first(b, a, c)).flatten();
        let day_first = iso(a, b, c).or_else(|| day_first(a, b, c));
        let mut dates: Vec<Date> = day_first.into_iter().chain(month_first).collect();
        dates.dedup();
        return (!dates.is_empty()).then(|| (dates.into_iter().map(When::Day).collect(), 1));
    }
    let words = [*first, *typed.get(1)?].map(plain_word);
    let [Some(first), Some(second)] = words else {
        return None;
    };
    if let Some((year, month)) = month_of_year(first, second) {
        return Some((vec![When::Month(year, month)], 2));
    }
    let (day, month) = day(first)
        .zip(Month::named(second))
        .or_else(|| day(second).zip(Month::named(first)))?;
    let year = typed
        .get(2)
        .and_then(|typed| plain_word(typed))
        .filter(|year| is_year(year));
    let length = if year.is_some() { 3 } else { 2 };
    let year = year.map(str::to_owned);
    Some((vec![When::Day(Date { day, month, year })], length))
}

/// "June 2026", in either order.
fn month_of_year(first: &str, second: &str) -> Option<(String, Month)> {
    let (month, year) = [(first, second), (second, first)]
        .into_iter()
        .find(|(_, year)| is_year(year))?;
    Some((year.to_owned(), Month::named(month)?))
}

/// `2026-06`, written with a dash.
fn year_and_month(year: &str, month: &str, text: &str) -> Option<When> {
    let is_written = month.len() == 2 && text.contains(&format!("{year}-{month}"));
    let month = month_number(month).filter(|_| is_written && is_year(year))?;
    Some(When::Month(year.to_owned(), month))
}

fn plain_word(typed: &QueryTerm) -> Option<&str> {
    match typed.quoting {
        Quoting::Plain => typed.single().map(|word| word.text.as_str()),
        Quoting::Quoted => None,
    }
}

/// `2026-03-14`.
fn iso(year: &str, month: &str, day: &str) -> Option<Date> {
    (month.len() == 2 && day.len() == 2).then(|| in_digits(day, month, year))?
}

/// `14.03.2026` and `14.3.2026`, as in most of Europe.
fn day_first(day: &str, month: &str, year: &str) -> Option<Date> {
    (month.len() <= 2 && day.len() <= 2).then(|| in_digits(day, month, year))?
}

/// `31.7.`, as Germans write a date of this year. Without the second dot it is any number, such as a
/// version.
fn day_and_month(day: &str, month: &str, text: &str) -> Option<Date> {
    let written = format!("{day}.{month}.");
    let is_written = text.split_whitespace().any(|word| word == written);
    let is_short = is_written && day.len() <= 2 && month.len() <= 2;
    is_short.then_some(Date {
        day: day_number(day)?,
        month: month_number(month)?,
        year: None,
    })
}

fn in_digits(day: &str, month: &str, year: &str) -> Option<Date> {
    Some(Date {
        day: day_number(day)?,
        month: month_number(month)?,
        year: Some(is_year(year).then(|| year.to_owned())?),
    })
}

fn month_number(digits: &str) -> Option<Month> {
    Month::new(digits.parse().ok().filter(|_| is_number(digits))?)
}

fn is_year(word: &str) -> bool {
    word.len() == 4 && is_number(word)
}

/// `14`, or `14th`.
fn day(word: &str) -> Option<u8> {
    let endings = ["st", "nd", "rd", "th"];
    let digits = endings.iter().find_map(|ending| word.strip_suffix(ending));
    day_number(digits.unwrap_or(word))
}

fn day_number(digits: &str) -> Option<u8> {
    let day = digits.parse().ok()?;
    (is_number(digits) && (1..=31).contains(&day)).then_some(day)
}

/// What a date is worth of which only a part is there.
fn in_part() -> Proof {
    Proof::new(Evidence::Whole, DATE_IN_PART)
}

impl Date {
    /// Its spellings without a year, in digits. Those with one are only looked for where they are a whole date.
    fn in_digits(&self, words: &dyn Vocabulary) -> Vec<Alternative> {
        let (Self { day, .. }, Month(month)) = (self, self.month);
        let in_part = in_part();
        let mut all = Vec::new();
        for text in [
            format!("{day}.{month}"),
            format!("{day:02}.{month:02}"),
            format!("{day}.{month:02}"),
        ] {
            // What follows can only be the year.
            let with_year = Alternative::word(format!("{text}."), WordEnd::Open, in_part);
            all.push(Alternative::word(text, WordEnd::Whole, in_part));
            all.push(with_year);
        }
        // Two hundred words take long to look up. Numbers of most decades are nowhere.
        let is_known = |decade: &u16| words.count(&decade.to_string(), WordEnd::Open) > 0;
        let years = DECADES
            .filter(is_known)
            .flat_map(|decade| decade * 10..(decade + 1) * 10);
        let of_years = years.map(|year| format!("{year}.{month:02}.{day:02}"));
        let known = of_years.filter(|date| words.count(date, WordEnd::Whole) > 0);
        all.extend(known.map(|date| Alternative::word(date, WordEnd::Whole, in_part)));
        all
    }

    fn spellings(&self, words: &dyn Vocabulary) -> Vec<Alternative> {
        let (day, day2) = (self.day.to_string(), format!("{:02}", self.day));
        let (month, month2) = (self.month.0.to_string(), format!("{:02}", self.month.0));
        let names = self.month.names();
        let without_year = |proof: Proof| {
            let day = day.as_str();
            let both = names
                .iter()
                .flat_map(move |name| [[day, name], [name, day]]);
            both.map(move |words| Alternative::phrase(&words, proof))
        };
        let Some(year) = self.year.as_deref() else {
            let named = without_year(Proof::FULL);
            return named.chain(self.in_digits(words)).collect();
        };
        let day = day.as_str();
        let named = names
            .iter()
            .flat_map(|name| [[day, name, year], [name, day, year]]);
        let joined = [
            format!("{year}.{month2}.{day2}"),
            format!("{day2}.{month2}.{year}"),
            format!("{day}.{month}.{year}"),
        ];
        named
            .map(|words| Alternative::phrase(&words, Proof::FULL))
            .chain(joined.map(|date| Alternative::word(date, WordEnd::Whole, Proof::FULL)))
            .chain(without_year(in_part()))
            .collect()
    }
}

#[cfg(test)]
#[path = "dates_tests.rs"]
mod tests;
