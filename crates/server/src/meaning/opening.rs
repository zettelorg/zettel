//! Opening the model.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use zettel_embed::{Embed, Model, NotOpened};

use crate::{Cpu, Lane};

/// Where the model comes from.
#[derive(Debug, Clone)]
pub(super) enum ModelSource {
    /// `ZETTEL_MEANING_MODEL`.
    Folder(PathBuf),
    /// There is none, or there is too little memory for it.
    Nowhere,
    /// A test has one.
    Ready(Arc<dyn Embed>),
}

/// Says in the log how it went. Without a model, search finds words as ever.
pub(super) async fn open(cpu: &Cpu, source: ModelSource) -> Option<Arc<dyn Embed>> {
    let folder = match source {
        ModelSource::Ready(model) => return Some(model),
        ModelSource::Nowhere => return None,
        ModelSource::Folder(folder) => folder,
    };
    let place = folder.display().to_string();
    let began = Instant::now();
    let error = match cpu.run(Lane::Meaning, move || open_in(&folder)).await {
        Ok(Ok(model)) => {
            let took = began.elapsed();
            tracing::info!(?took, "the model behind search by meaning is open");
            return Some(model);
        }
        Ok(Err(error)) => anyhow::Error::from(error),
        Err(panic) => panic.into(),
    };
    let error = format!("{error:#}");
    tracing::error!(
        %place,
        %error,
        "the model behind search by meaning cannot be opened, so search finds words only: ZETTEL_MEANING_MODEL is where \
         it should be"
    );
    None
}

/// Whether the model is there, as far as that is known without reading it.
pub(super) fn look_in(folder: &Path) -> Result<(), NotOpened> {
    if is_mock(folder) {
        Ok(())
    } else {
        Model::look(folder)
    }
}

/// For the end-to-end tests, whose server is compiled with this feature. No other one is: see the test below.
#[cfg(feature = "mock-model")]
fn is_mock(folder: &Path) -> bool {
    folder.join("mock-model").is_file()
}

#[cfg(not(feature = "mock-model"))]
fn is_mock(_: &Path) -> bool {
    false
}

fn open_in(folder: &Path) -> Result<Arc<dyn Embed>, NotOpened> {
    #[cfg(feature = "mock-model")]
    if is_mock(folder) {
        return Ok(Arc::new(zettel_embed_mock::MockModel::new()));
    }
    Ok(Arc::new(Model::open(folder)?))
}

#[cfg(test)]
mod tests {
    /// The image, and `mise run build`.
    #[test]
    fn no_server_for_people_has_the_model_of_the_tests() {
        let dockerfile = include_str!("../../../../Dockerfile");
        let tasks = include_str!("../../../../.mise/config.toml");
        let builds = dockerfile.lines().chain(tasks.lines());
        let builds =
            builds.filter(|line| line.contains("--release") && line.contains("zettel-server"));
        let builds: Vec<&str> = builds.collect();
        assert!(builds.len() >= 3, "{builds:?}");
        for build in builds {
            assert!(
                !build.contains("mock-model") && !build.contains("--all-features"),
                "{build}"
            );
        }
    }
}
