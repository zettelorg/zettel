//! Somebody who has to agree to the changes of a program.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use zettel_db::approval::{Approver, Deed};

/// Always decides the same, and remembers what it was asked about.
#[derive(Debug, Default)]
pub(crate) struct Always {
    agrees: bool,
    asked: Mutex<Vec<Deed>>,
}

impl Approver for Always {
    fn approves(&self, deed: &Deed) -> bool {
        self.list().push(deed.clone());
        self.agrees
    }

    /// Whoever approves does not tell upper case from lower, nor see what takes no space.
    fn look_of_title(&self, title: &str) -> String {
        title.to_lowercase()
    }

    fn look_of_name(&self, name: &str) -> String {
        name.to_lowercase().replace('\u{200b}', "")
    }
}

impl Always {
    pub(crate) fn new(agrees: bool) -> Arc<Self> {
        let asked = Mutex::default();
        Arc::new(Self { agrees, asked })
    }

    pub(crate) fn asked(&self) -> Vec<Deed> {
        self.list().clone()
    }

    fn list(&self) -> MutexGuard<'_, Vec<Deed>> {
        self.asked.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
