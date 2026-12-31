//! What each byte of JSON is, of a file for Zettel: enough to say what it will take, and to count comments and
//! properties without reading them.

/// What a byte is, or begins or ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Piece {
    /// Of a text, or of anything else that has a length.
    Run,
    /// The first of a text.
    Text,
    Object,
    /// The beginning of an item of a list at the top of the file, such as a file of a page.
    Item,
    List,
    /// One value ends, and another one comes.
    Between,
    End,
    /// The end of such an item.
    ItemEnd,
}

/// How far down it is looked at: that far is a comment, in the list of a thread, in the list of a page.
const DEEP: usize = 5;
const COMMENT: [u8; DEEP] = *b"{[{[{";
const ITEM: &[u8] = b"{[{";
const THREADS: &[u8] = b"threads";
const PROPERTIES: &[u8] = b"properties";
const DATABASE: &[u8] = b"database";
/// A column or a view.
const OF_DATABASE: &[u8] = b"{{[{";

/// What there was in a file so far.
#[derive(Debug, Default, Clone, Copy)]
pub(super) struct Counted {
    pub(super) comments: usize,
    pub(super) properties: usize,
    pub(super) is_database: bool,
    /// Columns and views.
    pub(super) of_database: usize,
}

/// Where in the file a byte is.
#[derive(Debug, Default)]
pub(super) struct Shape {
    is_in_text: bool,
    is_escaped: bool,
    /// What is open, from the outside in, as far as that is looked at.
    open: [u8; DEEP],
    depth: usize,
    /// The last text that was no part of a value of the file: the name of the field that comes. With one byte more than any
    /// that is looked for.
    field: [u8; PROPERTIES.len() + 1],
    field_bytes: usize,
    counted: Counted,
}

impl Shape {
    /// How much of each has begun.
    pub(super) fn counted(&self) -> Counted {
        self.counted
    }

    /// Counts what begins here, if it is any of that.
    fn count(&mut self) {
        let Some(open) = self.open.get(..self.depth) else {
            return;
        };
        match (self.field.get(..self.field_bytes), open) {
            (Some(THREADS), open) if open == COMMENT => self.counted.comments += 1,
            (Some(PROPERTIES), ITEM) => self.counted.properties += 1,
            (Some(DATABASE), b"{{") => self.counted.is_database = true,
            (Some(DATABASE), OF_DATABASE) => self.counted.of_database += 1,
            _ => {}
        }
    }

    pub(super) fn next(&mut self, byte: u8) -> Piece {
        if self.is_in_text {
            self.text(byte);
            return Piece::Run;
        }
        match byte {
            b'"' => {
                self.is_in_text = true;
                if self.depth == 1 {
                    self.field_bytes = 0;
                }
                Piece::Text
            }
            b'{' | b'[' => self.opened(byte),
            b'}' | b']' => {
                self.depth = self.depth.saturating_sub(1);
                match self.depth == 2 && self.open.starts_with(ITEM) {
                    true => Piece::ItemEnd,
                    false => Piece::End,
                }
            }
            b',' | b':' => Piece::Between,
            _ => Piece::Run,
        }
    }

    fn text(&mut self, byte: u8) {
        self.is_in_text = self.is_escaped || byte != b'"';
        self.is_escaped = !self.is_escaped && byte == b'\\';
        let is_of_name = self.is_in_text && self.depth == 1;
        let place = self.field.get_mut(self.field_bytes);
        if let Some(place) = place.filter(|_| is_of_name) {
            *place = byte;
            self.field_bytes += 1;
        }
    }

    fn opened(&mut self, byte: u8) -> Piece {
        if let Some(place) = self.open.get_mut(self.depth) {
            *place = byte;
        }
        self.depth = self.depth.saturating_add(1);
        self.count();
        match byte {
            b'{' if self.depth == 3 && self.open.starts_with(ITEM) => Piece::Item,
            b'{' => Piece::Object,
            _ => Piece::List,
        }
    }
}
