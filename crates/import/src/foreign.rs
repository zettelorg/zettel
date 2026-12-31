//! What a file says that names something of where the file comes from.

/// Something with ids in it that mean what they name **within the file that it was read from**, and nothing here.
///
/// An export of Zettel has the ids of its pages, files, threads and people in the same form as every id of this server.
/// Whoever wrote the file has chosen them: one can be that of a page here which they cannot open. So what the reader gives
/// is wrapped in this, and it is no `PageId` or `Block` to whoever makes pages: the types keep the two apart.
///
/// There is one way out, [`Foreign::to_translate`], for whoever puts an id of this server in the place of each one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Foreign<T>(T);

impl<T> Foreign<T> {
    /// Says of something that it is of the file. That is always safe to say.
    pub const fn new(of_the_file: T) -> Self {
        Self(of_the_file)
    }

    /// What the file says, to be written anew with ids of this server. A test of the server reads its sources, and knows
    /// each place that calls this.
    pub fn to_translate(self) -> T {
        self.0
    }

    /// The same for whoever only looks at it.
    pub(crate) const fn get(&self) -> &T {
        &self.0
    }
}

impl<T: PartialEq> Foreign<T> {
    /// Whether the file names the same as `ours`. True says nothing more: whoever wrote the file could have known it.
    #[must_use]
    pub fn says(&self, ours: &T) -> bool {
        self.0 == *ours
    }
}

/// The ids of the file by which a later import of the same thing knows it again. They are kept as text, in a column of
/// their own.
macro_rules! kept_as_text {
    ($($id:ident)+) => {
        $(impl Foreign<zettel_api::$id> {
            /// As it is written in the file.
            #[must_use]
            pub fn as_text(&self) -> String {
                self.0.0.to_string()
            }
        })+
    };
}

kept_as_text! { FileId PageId SpaceId }
