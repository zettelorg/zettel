//! A fixed text, and what a model makes of it. Another model makes something else of it, whatever it is called.

use zettel_meaning::{MadeBy, OfText, PassageVector, Passages, Piece, QueryVector, Stored, cut};

/// It says something, so that no model takes it for nothing.
const TEXT: &str =
    "The boat leaves the harbour at six, and the bread for the journey is in the blue bag.";
/// Two answers of one model are as near as this, also on another machine and beside other texts.
const SAME: f32 = 0.98;

pub(super) fn text(before_page: &str) -> String {
    format!("{before_page}{TEXT}")
}

/// As it is stored. `None` if a model has no numbers for it.
pub(super) fn store(made_by: MadeBy, numbers: &[f32]) -> Option<Vec<u8>> {
    let vector = PassageVector::of(made_by, numbers).ok()?;
    let mut passages = Passages::<OfText>::none(made_by);
    let hash = cut(TEXT, []).next().as_ref().map(Piece::hash)?;
    passages.push(hash, &vector).ok()?;
    Some(passages.to_stored())
}

pub(super) fn read(stored: &[u8], made_by: MadeBy) -> Option<PassageVector> {
    let stored = Stored {
        mark: made_by.to_stored(),
        passages: stored,
    };
    let passages: Passages<OfText> = stored.read(made_by).ok()??;
    let hash = passages.hashes().next()?;
    passages.vectors(hash).next()
}

/// Whether the model that has made `before` of the text makes the same of it still.
pub(super) fn is_the_same(before: &PassageVector, now: &[f32]) -> bool {
    let now = QueryVector::of(before.made_by(), now).ok();
    now.and_then(|now| now.cosine(before)) >= Some(SAME)
}

#[cfg(test)]
mod tests {
    use zettel_meaning::Size;

    use super::*;

    #[test]
    fn what_a_model_has_made_is_known_again() {
        let made_by = MadeBy::model(Size::new(64).unwrap(), &["a model"]);
        let numbers: Vec<f32> = (0..64_u8).map(|n| f32::from(n % 7) - 3.0).collect();
        let stored = store(made_by, &numbers).unwrap();
        let before = read(&stored, made_by).unwrap();
        let about = |by: f32| numbers.iter().map(|x| x + by).collect::<Vec<_>>();
        assert!(is_the_same(&before, &numbers) && is_the_same(&before, &about(0.01)));
        assert!(!is_the_same(&before, &about(2.0)));
        assert!(!is_the_same(&before, &numbers[1..]));
        assert!(!is_the_same(&before, &[f32::NAN; 64]));
        assert!(store(made_by, &[0.0; 64]).is_none());
        assert!(read(&stored[1..], made_by).is_none());
    }
}
