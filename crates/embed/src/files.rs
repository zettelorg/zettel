//! Which files the model is.

use std::fs::File;
use std::io::{self, Read as _, Seek as _};
use std::path::Path;

use sha2::{Digest as _, Sha256};

use super::NotOpened;

// `scripts/meaning/fetch-model.sh` reads these from here, so there is one copy. Each on a line of its own.
pub(crate) const REPOSITORY: &str = "hotchpotch/bekko-embedding-v1-a25m";
pub(crate) const REVISION: &str = "44f0b8af0f487acd0ccf1a7cb7ae7a29a6dfc09c";
pub(crate) const NETWORK: ModelFile = ModelFile {
    path: "onnx/model.onnx",
    sha256: "d676a3d4f769e63de4bf6778068761eced1721f29b1b6909e94b3f9544e2edd3",
    bytes: 199_300_251,
};
pub(crate) const WORDS: ModelFile = ModelFile {
    path: "tokenizer.json",
    sha256: "8bd47075711f75a143d1b78e01a41cc65c1c591b00d3cfeffc23db07adce1392",
    bytes: 34_363_442,
};

/// A file, by its place in the repository, which is its place in the folder too.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ModelFile {
    pub(crate) path: &'static str,
    pub(crate) sha256: &'static str,
    /// Its length, to know most of the wrong ones without reading them.
    pub(crate) bytes: u64,
}

impl ModelFile {
    /// Whether it is there and has the right length.
    pub(crate) fn look(self, folder: &Path) -> Result<(), NotOpened> {
        let file = std::fs::metadata(folder.join(self.path));
        let file = file.map_err(|source| self.unreadable(source))?;
        if file.is_file() && file.len() == self.bytes {
            Ok(())
        } else {
            Err(NotOpened::Another { file: self.path })
        }
    }

    /// Opens it, and reads all of it once to see that it is the right one. The file stays the same one when another
    /// is put in its place later.
    pub(crate) fn open(self, folder: &Path) -> Result<File, NotOpened> {
        let unreadable = |source| self.unreadable(source);
        let mut file = File::open(folder.join(self.path)).map_err(unreadable)?;
        if checksum(&mut file).map_err(unreadable)? == self.sha256 {
            Ok(file)
        } else {
            Err(NotOpened::Another { file: self.path })
        }
    }

    pub(crate) fn unreadable(self, source: io::Error) -> NotOpened {
        NotOpened::Unreadable {
            file: self.path,
            source,
        }
    }

    pub(crate) fn not_understood(self, what: impl ToString) -> NotOpened {
        NotOpened::NotUnderstood {
            file: self.path,
            what: what.to_string(),
        }
    }
}

/// Of a whole file, which is at its beginning again afterwards.
fn checksum(file: &mut File) -> io::Result<String> {
    let mut hash = Sha256::new();
    let mut part = vec![0; 1 << 18];
    loop {
        let read = file.read(&mut part)?;
        let Some(new @ [_, ..]) = part.get(..read) else {
            break;
        };
        hash.update(new);
    }
    file.rewind()?;
    Ok(hex::encode(hash.finalize()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The container image has the same model, or it would not be opened there.
    #[test]
    fn the_image_has_this_model() {
        let dockerfile = include_str!("../../../Dockerfile");
        let from = format!("ARG MODEL=https://huggingface.co/{REPOSITORY}/resolve/{REVISION}\n");
        assert!(dockerfile.contains(&from), "{from}");
        for ModelFile { path, sha256, .. } in [NETWORK, WORDS] {
            let added = format!(
                "--checksum=sha256:{sha256} \\\n    ${{MODEL}}/{path} /layer/model/{path}\n"
            );
            assert!(dockerfile.contains(&added), "{added}");
        }
        let licence = include_str!("../../../deploy/model/LICENSE");
        assert!(licence.contains(REPOSITORY) && licence.contains(REVISION));
    }
}
