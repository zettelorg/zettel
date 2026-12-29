//! Which of the places where texts can stand are taken, for all of them together.

use std::collections::BTreeMap;
use std::ops::Range;

use super::numbers::{At, Run, ShapeNo, Steps};

/// Where a text of some letters can stand. Texts of the same letters are one `shape`: it makes no
/// difference which of them stands here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Place {
    pub(super) letters: Range<At>,
    pub(super) shape: ShapeNo,
    /// How many of the letters are letters of the text. The others are of stretches that have gone from
    /// between them.
    pub(super) of_text: usize,
}

/// What a way costs that goes on by one place, in steps: about as long as it takes to compare so many
/// letters. It is kept until the end, with the place that it took, so the steps of a claim are also the
/// most memory that weighing takes.
const WAY: usize = 32;

/// What each shape costs that such a way counts: its number is copied, and compared with those of the
/// other ways that have come as far.
const SHAPE: usize = 4;

/// Places that have no letter in common: how many letters of texts they have together, how many letters
/// with those of stretches, and the last of the places.
#[derive(Clone, Copy, Default)]
struct Way {
    letters: (usize, usize),
    last: Option<usize>,
}

/// How many places a way has taken of each shape that has more places than texts.
type Taken = Vec<usize>;

struct Ways<'a, Texts> {
    /// Sorted by where they begin.
    places: &'a [Place],
    /// How many texts there are for a place: those of its shape that are old enough to stand there.
    texts: Texts,
    /// The shapes that have more places than texts, each with its number in a `Taken`.
    counted: BTreeMap<ShapeNo, usize>,
    /// Whether a place has no letter in common with another one.
    alone: Vec<bool>,
    /// Each place that a way has taken, with the one that it took before.
    trail: Vec<(usize, Option<usize>)>,
    /// The ways that have come as far as a letter, the best one for each `Taken`.
    open: BTreeMap<At, BTreeMap<Taken, Way>>,
    best: Way,
}

impl<'a, Texts: Fn(&Place) -> usize> Ways<'a, Texts> {
    fn new(places: &'a [Place], texts: Texts) -> Self {
        let mut seen: BTreeMap<ShapeNo, usize> = BTreeMap::new();
        let mut counted = BTreeMap::new();
        for place in places {
            let seen = seen.entry(place.shape).or_default();
            *seen += 1;
            if *seen > texts(place) {
                let number = counted.len();
                counted.entry(place.shape).or_insert(number);
            }
        }
        let none = vec![0; counted.len()];
        let open = BTreeMap::from([(At(0), BTreeMap::from([(none, Way::default())]))]);
        Self {
            places,
            texts,
            counted,
            alone: alone(places),
            trail: Vec::new(),
            open,
            best: Way::default(),
        }
    }

    /// A way has come as far as this letter. Of two that have taken as many places of each shape, the
    /// one with more letters of texts stays, and then the one with more letters of stretches. With as
    /// many of both either would do: it is the same one each time.
    fn put(&mut self, at: At, taken: Taken, way: Way) {
        let here = self.open.entry(at).or_default();
        let is_better = |old: &Way| way.letters > old.letters;
        if here.get(&taken).is_none_or(is_better) {
            here.insert(taken, way);
        }
    }

    /// The way that takes this place as well, if there is a text left for it. Returns whether there was.
    fn take(&mut self, index: usize, taken: &Taken, way: Way) -> bool {
        let Some(place) = self.places.get(index) else {
            return false;
        };
        let mut taken = taken.clone();
        let counted = self.counted.get(&place.shape);
        if let Some(taken) = counted.and_then(|number| taken.get_mut(*number)) {
            if *taken >= (self.texts)(place) {
                return false;
            }
            *taken += 1;
        }
        self.trail.push((index, way.last));
        let (of_texts, all) = way.letters;
        let way = Way {
            letters: (of_texts + place.of_text, all + place.letters.letters()),
            last: self.trail.len().checked_sub(1),
        };
        self.put(place.letters.end, taken, way);
        true
    }

    /// The ways that have come as far as the next letter which a way has come to. They go on with each
    /// place that begins there, and without. The work of each is taken from `steps` before it is done: a
    /// way that they do not pay for stays where it is, with those behind it, and no step is left. `None`
    /// at the end.
    fn step(&mut self, next: &mut usize, steps: &mut Steps) -> Option<()> {
        let (at, mut here) = self.open.pop_first()?;
        let places = self.places.get(*next..).unwrap_or_default();
        *next += places.partition_point(|place| place.letters.start < at);
        let places = self.places.get(*next..).unwrap_or_default();
        let begin_here = *next..*next + places.partition_point(|place| place.letters.start == at);
        let work = (begin_here.len() + 1) * (WAY + SHAPE * self.counted.len());
        // Without a place that begins here, on to the next one that does.
        let on = match places.first() {
            Some(place) if place.letters.start > at => place.letters.start,
            Some(_) => at + 1,
            None => {
                // Each of them was paid for when it came here, and to compare it costs no more: that
                // is done also when the steps do not pay for it once again.
                let _paid = steps.pay(here.len() * work);
                self.end(here);
                return Some(());
            }
        };
        while let Some((taken, way)) = here.pop_first() {
            if steps.pay(work).is_none() {
                here.insert(taken, way);
                self.open.insert(at, here);
                return Some(());
            }
            self.go_on(&taken, way, begin_here.clone(), on);
        }
        Some(())
    }

    /// A way goes on from the letter that it has come to: with each of the places that begin there, and
    /// without, to the letter `on`. A place that has no letter in common with another one is taken if it
    /// can be: to leave it out would be good for nothing.
    fn go_on(&mut self, taken: &Taken, way: Way, begin_here: Range<usize>, on: At) {
        let mut needs_no_other_way = false;
        for index in begin_here {
            let is_alone = self.alone.get(index) == Some(&true);
            needs_no_other_way |= self.take(index, taken, way) && is_alone;
        }
        if !needs_no_other_way {
            self.put(on, taken.clone(), way);
        }
    }

    /// No place begins behind these ways.
    fn end(&mut self, ways: BTreeMap<Taken, Way>) {
        for way in ways.into_values() {
            if way.letters > self.best.letters {
                self.best = way;
            }
        }
    }

    /// The places of the best way, in their order.
    fn best(mut self) -> Vec<Place> {
        while let Some((_, ways)) = self.open.pop_first() {
            self.end(ways);
        }
        let mut taken = Vec::new();
        let mut last = self.best.last;
        while let Some((index, before)) = last.and_then(|at| self.trail.get(at)) {
            taken.extend(self.places.get(*index).cloned());
            last = *before;
        }
        taken.reverse();
        taken
    }
}

/// Which of these places, sorted by where they begin, have no letter in common with another one.
fn alone(places: &[Place]) -> Vec<bool> {
    let mut reach = At(0);
    let places_behind = places.iter().skip(1).map(Some).chain([None]);
    let alone = places.iter().zip(places_behind).map(|(place, behind)| {
        let is_free_before = reach <= place.letters.start;
        reach = reach.max(place.letters.end);
        is_free_before && behind.is_none_or(|behind| place.letters.end <= behind.letters.start)
    });
    alone.collect()
}

/// Places that have no letter in common, of each shape no more than there are texts for them, with the
/// most letters of texts that such places can have together, and of those ways one with the most stretches
/// that a page has put back with them. They come out in their order. `texts` says how many
/// texts of its shape can stand at a place: the more, the later the place is. The work is taken from
/// `steps`, and none is done that they do not pay for: when too few are left, the best that was found by
/// then comes out.
pub(super) fn most_letters(
    mut places: Vec<Place>,
    texts: impl Fn(&Place) -> usize,
    steps: &mut Steps,
) -> Vec<Place> {
    places.sort_by_key(|place| (place.letters.start, place.letters.end));
    let mut ways = Ways::new(&places, texts);
    let mut next = 0;
    while steps.are_left() && ways.step(&mut next, steps).is_some() {}
    ways.best()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(shape: usize, letters: Range<usize>) -> Place {
        let of_text = letters.len();
        Place {
            letters: At(letters.start)..At(letters.end),
            shape: ShapeNo(shape),
            of_text,
        }
    }

    fn best(places: &[Place], texts: impl Fn(&Place) -> usize) -> Vec<Place> {
        let mut steps = Steps::of(usize::MAX);
        most_letters(places.to_vec(), texts, &mut steps)
    }

    /// What is left of so many steps when these places were weighed, and the places that were taken.
    fn with_steps(
        steps: usize,
        places: &[Place],
        texts: impl Fn(&Place) -> usize,
    ) -> (usize, Vec<Place>) {
        let (all, mut steps) = (steps, Steps::of(steps));
        let taken = most_letters(places.to_vec(), texts, &mut steps);
        (all - steps.used(), taken)
    }

    /// Each place is of a shape of its own, with one text.
    fn taken(all: &[Range<usize>]) -> Vec<Range<usize>> {
        let places = all.iter().cloned().enumerate();
        let places: Vec<_> = places
            .map(|(shape, letters)| place(shape, letters))
            .collect();
        let taken = best(&places, |_| 1);
        taken.iter().map(|place| place.letters.places()).collect()
    }

    /// How many places of each of two shapes.
    fn of_each(taken: &[Place]) -> [usize; 2] {
        [0, 1].map(|shape| {
            let of_shape = taken.iter().filter(|place| place.shape == ShapeNo(shape));
            of_shape.count()
        })
    }

    /// One long text in the middle would leave two short ones without a place. The two have more letters.
    #[test]
    fn the_most_letters_are_letters_of_a_text() {
        assert_eq!(taken(&[0..3, 2..5, 4..7]), [0..3, 4..7]);
        assert_eq!(taken(&[0..3, 1..8, 4..7]).first(), Some(&(1..8)));
        assert_eq!(taken(&[0..2, 1..6, 5..7, 7..9]), [1..6, 7..9]);
        assert_eq!(taken(&[0..2, 2..4, 1..3]), [0..2, 2..4]);
        assert_eq!(taken(&[]), []);
    }

    /// "1", "111": two texts "1" and one text "11". Four times "1" would be as many letters, and would
    /// leave "11" without a place.
    #[test]
    fn no_more_places_are_taken_than_there_are_texts_of_the_letters() {
        let ones = [0..1, 1..2, 2..3, 3..4].map(|letters| place(0, letters));
        let twos = [1..3, 2..4].map(|letters| place(1, letters));
        let places: Vec<_> = ones.into_iter().chain(twos).collect();
        let texts = |place: &Place| [2, 1].get(place.shape.0).copied().unwrap_or(0);
        assert_eq!(of_each(&best(&places, texts)), [2, 1]);
        // With one text "1" a letter is left over, and stays free.
        assert_eq!(of_each(&best(&places, |_| 1)), [1, 1]);
        // And no text, no place.
        assert_eq!(best(&places, |_| 0), []);
    }

    /// Of two texts one is old enough for the first place, and both are for the last one.
    #[test]
    fn a_text_stands_only_where_it_is_old_enough() {
        let places = [place(0, 0..2), place(0, 3..5), place(0, 6..8)];
        let texts = |place: &Place| if place.letters.start < At(3) { 0 } else { 2 };
        assert_eq!(best(&places, texts), [place(0, 3..5), place(0, 6..8)]);
        let texts = |place: &Place| if place.letters.start < At(6) { 1 } else { 2 };
        let taken = best(&places, texts);
        assert_eq!(taken.len(), 2);
        assert_eq!(taken.last(), Some(&place(0, 6..8)));
    }

    /// "abbb" can be "ab" with the "bb" that has gone from it, or "ab" and another text "bb". Both ways
    /// have four letters, and the second has more of texts.
    #[test]
    fn letters_of_a_text_count_before_those_of_a_stretch() {
        let with_stretch = Place {
            of_text: 2,
            ..place(0, 0..4)
        };
        let places = [with_stretch.clone(), place(0, 0..2), place(1, 2..4)];
        assert_eq!(best(&places, |_| 1), [place(0, 0..2), place(1, 2..4)]);
        // Without the other text the stretch is taken with it: a page has put back what it saw.
        assert_eq!(best(&places[..2], |_| 1), [with_stretch]);
    }

    /// A letter alone is waited for once and stands at sixty places, and so do nineteen other letters.
    /// None of the places has a letter in common with another one, so there is nothing to weigh: one way
    /// goes on from each of them.
    #[test]
    fn places_that_are_in_the_way_of_no_other_are_taken_without_weighing() {
        let places: Vec<_> = (0..1_200).map(|at| place(at % 20, at..at + 1)).collect();
        let all = 1 << 20;
        let (left, taken) = with_steps(all, &places, |_| 1);
        assert_eq!(taken.len(), 20);
        assert!(
            all - left <= 1_210 * 2 * (WAY + 20 * SHAPE),
            "{}",
            all - left
        );
    }

    /// Ten thousand times "aa", and three texts "a" and three "aa": every three of each are a way.
    #[test]
    fn when_the_steps_are_used_up_the_best_so_far_comes_out() {
        let places = (0..10_000).flat_map(|at| {
            let twice = 2 * at;
            [place(0, twice..twice + 1), place(1, twice..twice + 2)]
        });
        let places: Vec<_> = places.collect();
        assert_eq!(of_each(&best(&places, |_| 3)), [3, 3]);
        // Enough for the way that takes the second "aa", and not for those that go on behind it: one way
        // at the first letter with two places, two at the second letter with none, and at the third the
        // first two of three, with two places each.
        let enough = (3 + 2 + 2 * 3) * (WAY + 2 * SHAPE);
        let (left, taken) = with_steps(enough, &places, |_| 3);
        assert_eq!((left, of_each(&taken)), (0, [0, 2]));
        // A step less, and the way that has the first "aa" goes on no more.
        let (left, taken) = with_steps(enough - 1, &places, |_| 3);
        assert_eq!((left, of_each(&taken)), (0, [0, 1]));
        // Three steps pay for no way.
        assert_eq!(with_steps(3, &places, |_| 3), (0, Vec::new()));
    }

    /// What a way costs is known before it goes on. A thousand texts begin at the first letter: a way
    /// that the steps do not pay for takes none of them, by however little.
    #[test]
    fn a_way_that_the_steps_do_not_pay_for_does_not_go_on() {
        let places: Vec<_> = (0..1_000).map(|shape| place(shape, 0..shape + 1)).collect();
        let way = 1_001 * WAY;
        assert_eq!(with_steps(way - 1, &places, |_| 1), (0, Vec::new()));
        let taken = vec![place(999, 0..1_000)];
        assert_eq!(with_steps(way, &places, |_| 1), (0, taken));
    }
}
