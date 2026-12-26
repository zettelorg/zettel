//! Pages that people have open, and edit together.
//!
//! What a room decides is in `zettel-collab`, which does no I/O. This is what is around it: the sockets, the
//! database, the clock and the threads.

mod socket;
mod store;

pub use store::{BodyStore, Stored, WriterDb};

use std::sync::Arc;

use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::{AppState, Cpu};

/// The open pages of this server. Clones share them.
#[derive(Debug, Clone)]
pub struct Collab {
    inner: Arc<Inner>,
}

#[derive(Debug)]
struct Inner {
    /// `None` for a server that may not write bodies. Nobody can open a page there, and everything else
    /// works.
    store: Option<Arc<dyn BodyStore>>,
    cpu: Cpu,
}

impl Collab {
    /// Rooms that save in `store`, and compute on `cpu`.
    #[must_use]
    pub fn new(store: impl BodyStore, cpu: Cpu) -> Self {
        Self::with_store(Some(Arc::new(store)), cpu)
    }

    /// No rooms at all.
    #[must_use]
    pub fn closed(cpu: Cpu) -> Self {
        Self::with_store(None, cpu)
    }

    fn with_store(store: Option<Arc<dyn BodyStore>>, cpu: Cpu) -> Self {
        Self {
            inner: Arc::new(Inner { store, cpu }),
        }
    }

    /// Where the pages are saved, if they can be opened here.
    #[must_use]
    pub fn store(&self) -> Option<&Arc<dyn BodyStore>> {
        self.inner.store.as_ref()
    }

    #[must_use]
    pub fn cpu(&self) -> &Cpu {
        &self.inner.cpu
    }
}

pub(crate) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new().routes(routes!(socket::open_page_socket))
}
