//! What several unit tests need.

use std::path::Path;
use std::time::Instant;

use super::Model;

/// The real model, from the folder that `ZETTEL_MEANING_MODEL` names. The setup script of nextest sets it if
/// `mise run fetch:model` was run, and says so if it was not: then there is none here, and its tests test nothing.
/// Whoever names a folder means it, so a wrong one fails.
pub(super) fn model() -> Option<Model> {
    let Some(folder) = std::env::var_os("ZETTEL_MEANING_MODEL") else {
        eprintln!("SKIPPED: there is no model. `mise run fetch:model` gets it.");
        return None;
    };
    Model::look(Path::new(&folder)).unwrap();
    let begin = Instant::now();
    let model = Model::open(Path::new(&folder)).unwrap();
    eprintln!("opened in {:?}", begin.elapsed());
    Some(model)
}
