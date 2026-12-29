//! Whether every thread has a comment, every comment can be read, and every notification is about a comment
//! that is where it says.

use zettel_db::DbError;
use zettel_db::comments::InspectedComments;

use super::{Look, News, PART, readable};

const THREADS: &str = "comment_threads";
const COMMENTS: &str = "comments";
const NOTIFICATIONS: &str = "notifications";

impl<F: FnMut(News)> Look<'_, F> {
    pub(super) async fn at_comments(&mut self) -> Result<(), DbError> {
        let mut walk = self.through(THREADS);
        loop {
            // What cannot be read here is known since the tables were read.
            match readable(self.db.inspect_threads(&mut walk, PART).await)? {
                Some(None) => break,
                Some(Some(part)) => self.name_comments(part, 0),
                None => {}
            }
        }
        let mut walk = self.through(COMMENTS);
        loop {
            match readable(self.db.inspect_comments(&mut walk, PART).await)? {
                Some(None) => break,
                Some(Some(part)) => {
                    let looked_at = part.looked_at;
                    self.name_comments(part, looked_at);
                }
                None => {}
            }
        }
        let mut walk = self.through(NOTIFICATIONS);
        loop {
            match readable(self.db.inspect_notifications(&mut walk, PART).await)? {
                Some(None) => return Ok(()),
                Some(Some(part)) => self.name_notifications(part),
                None => {}
            }
        }
    }

    /// A notification that names a comment where it is not is counted by itself: the comment can be read, and
    /// several people can have been told of one.
    fn name_notifications(&mut self, part: InspectedComments) {
        for damaged in part.damaged {
            self.found.damaged_notifications += 1;
            (self.tell)(News::DamagedComment(damaged));
        }
    }

    fn name_comments(&mut self, part: InspectedComments, comments: u64) {
        self.found.comments += comments;
        for damaged in part.damaged {
            self.found.damaged_comments += 1;
            (self.tell)(News::DamagedComment(damaged));
        }
    }
}
