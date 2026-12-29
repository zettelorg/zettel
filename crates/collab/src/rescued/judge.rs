//! Whether texts can stand in what an update writes, by trying every way. It knows nothing of how the
//! room looks for them, and reads letters of one byte only.

use std::ops::Range;

/// A text that the room waits for, as a test knows it.
#[derive(Debug, Clone)]
pub(super) struct Lost {
    /// The clock of its first letter.
    pub(super) clock: u64,
    pub(super) letters: String,
    /// What has gone from between its letters, each before the letter with this number.
    pub(super) gone: Vec<(usize, String)>,
}

impl Lost {
    pub(super) fn new(clock: u64, letters: &str) -> Self {
        Self {
            clock,
            letters: letters.to_owned(),
            gone: Vec::new(),
        }
    }

    /// What the room waits for of a text that began at this clock, when the letters with these clocks
    /// have gone from its note since. `None` when that is all of them.
    pub(super) fn without(clock: u64, text: &str, gone: &Range<u64>) -> Option<Self> {
        let is_left = |at: &usize| !gone.contains(&(clock + *at as u64));
        let first = (0..text.len()).find(is_left)?;
        let last = (0..text.len()).rfind(is_left)?;
        let mut lost = Self::new(clock + first as u64, "");
        let mut went = String::new();
        for at in first..=last {
            if !is_left(&at) {
                went.push_str(&text[at..=at]);
                continue;
            }
            if !went.is_empty() {
                let before = lost.letters.len();
                lost.gone.push((before, std::mem::take(&mut went)));
            }
            lost.letters.push_str(&text[at..=at]);
        }
        Some(lost)
    }

    /// Whether these clocks, which the room says have arrived, are its own.
    pub(super) fn is_among(&self, clocks: &[Range<u64>]) -> bool {
        clocks.iter().any(|range| range.contains(&self.clock))
    }

    /// Every way in which a page can have written it: with each stretch that has gone, or without.
    fn forms(&self) -> Vec<String> {
        let mut forms = vec![String::new()];
        let mut from = 0;
        for (before, gone) in &self.gone {
            let letters = &self.letters[from..*before];
            let with =
                |form: &String| [format!("{form}{letters}"), format!("{form}{letters}{gone}")];
            forms = forms.iter().flat_map(with).collect();
            from = *before;
        }
        let rest = &self.letters[from..];
        forms.iter().map(|form| format!("{form}{rest}")).collect()
    }

    /// Every place where it reads: the writing and the letters.
    fn places(&self, writings: &[String]) -> Vec<(usize, Range<usize>)> {
        let mut places = Vec::new();
        for (form, (writing, letters)) in self
            .forms()
            .iter()
            .flat_map(|form| writings.iter().enumerate().map(move |at| (form, at)))
        {
            let starts = (0..letters.len()).filter(|start| letters[*start..].starts_with(&**form));
            places.extend(starts.map(|start| (writing, start..start + form.len())));
        }
        places
    }
}

/// Whether all of these can stand in what was written at once: each in one writing, and no letter for
/// two of them.
pub(super) fn can_stand(texts: &[&Lost], writings: &[String]) -> bool {
    let mut used: Vec<_> = writings
        .iter()
        .map(|text| vec![false; text.len()])
        .collect();
    stand(texts, writings, &mut used)
}

fn stand(texts: &[&Lost], writings: &[String], used: &mut [Vec<bool>]) -> bool {
    let Some((text, rest)) = texts.split_first() else {
        return true;
    };
    for (writing, letters) in text.places(writings) {
        if used[writing][letters.clone()].contains(&true) {
            continue;
        }
        used[writing][letters.clone()].fill(true);
        let is_way = stand(rest, writings, used);
        used[writing][letters].fill(false);
        if is_way {
            return true;
        }
    }
    false
}

/// How the room has answered a page: what it says has arrived, held against every way.
#[derive(Debug, Default)]
pub(super) struct Verdict {
    /// Pages on which all that the room waits for can stand, and pages on which it cannot.
    pub(super) honest: usize,
    pub(super) other: usize,
    /// What the room took for arrived although it cannot all stand there: letters would be lost.
    pub(super) made_up: Vec<String>,
    /// Pages on which all can stand, and the room has not seen all: text would come twice.
    pub(super) not_seen: Vec<String>,
}

impl Verdict {
    /// `clocks` is what the room says has arrived of `lost`, in what was written.
    pub(super) fn hear(&mut self, lost: &[Lost], writings: &[String], clocks: &[Range<u64>]) {
        let all: Vec<_> = lost.iter().collect();
        let found: Vec<_> = lost.iter().filter(|text| text.is_among(clocks)).collect();
        let case = || format!("{lost:?} in {writings:?}: {clocks:?}");
        if !can_stand(&found, writings) {
            self.made_up.push(case());
        }
        if !can_stand(&all, writings) {
            self.other += 1;
            return;
        }
        self.honest += 1;
        if found.len() < all.len() {
            self.not_seen.push(case());
        }
    }

    /// Nothing was made up and nothing was overlooked.
    pub(super) fn is_right(&self) -> Result<(), String> {
        let first = |cases: &[String]| format!("{}, as {:?}", cases.len(), cases.first());
        if self.made_up.is_empty() && self.not_seen.is_empty() {
            return Ok(());
        }
        let (made_up, not_seen) = (first(&self.made_up), first(&self.not_seen));
        Err(format!("made up: {made_up}; not seen: {not_seen}"))
    }
}

#[test]
fn the_judge_knows_a_text_with_what_went_from_it() {
    let lost = Lost::without(10, "w5;w3;w1;", &(13..16)).unwrap();
    assert_eq!((lost.clock, &*lost.letters), (10, "w5;w1;"));
    assert_eq!(lost.gone, [(3, "w3;".to_owned())]);
    assert_eq!(lost.forms(), ["w5;w1;", "w5;w3;w1;"]);
    // What went at its end stood between no two of its letters.
    let lost = Lost::without(10, "w5;w3;w1;", &(8..13)).unwrap();
    assert_eq!(
        (lost.clock, &*lost.letters, lost.gone.len()),
        (13, "w3;w1;", 0)
    );
    assert!(Lost::without(10, "w5;", &(10..13)).is_none());
    let (one, other) = (Lost::new(1, "ab"), Lost::new(5, "b"));
    assert!(can_stand(&[&one, &other], &["bab".to_owned()]));
    assert!(!can_stand(&[&one, &other], &["ab".to_owned()]));
    assert!(!can_stand(&[&one], &["a".to_owned(), "b".to_owned()]));
}
