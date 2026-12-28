//! Taking the metadata apart as it comes, one entry of the tree after the other.
//!
//! The metadata of a large export has some hundred megabytes, and every note is written into the list of the one above
//! it. So nothing here holds more than the entries that are open at the moment, each without what is below it, and
//! nothing calls itself: the depth of the tree costs no stack.
//!
//! The text is untrusted. Its structure is checked here, and what an entry says when it is read: see `entry.rs`.

use std::io::{self, Read};

use super::MetaError;
use super::json::repair;

/// How deep arrays and objects may be in each other within one entry. Trilium's own go four levels deep.
const MAX_NESTING: usize = 64;

/// How much the open entries may have together, each without what is below it.
const MAX_OPEN_BYTES: usize = 32 * 1024 * 1024;

/// The field with the entries below another one.
const CHILDREN: &str = "children";

/// One entry, once all of it has been seen.
#[derive(Debug)]
pub(super) struct Entry {
    /// How many entries begin before it: parents before what is below them, and siblings in their order.
    pub(super) number: usize,
    /// The number of the entry whose list it is in.
    pub(super) parent: Option<usize>,
    /// Its JSON, without the field `children`. Everything else is as it was, in its order, but without spaces between
    /// the fields and with what [`repair`] does. It need not be an object.
    pub(super) json: String,
    pub(super) children: Children,
}

/// What an entry has below it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Children {
    /// Nothing, or an empty list.
    #[default]
    None,
    Some,
    /// Something that is not a list.
    Malformed,
}

/// The fields around the tree.
#[derive(Debug, Default)]
pub(super) struct Head {
    pub(super) format_version: Option<String>,
    pub(super) app_version: Option<String>,
    pub(super) has_files: bool,
}

/// Why the metadata was not read to its end.
#[derive(Debug)]
pub(crate) enum Broken {
    Meta(MetaError),
    /// Its bytes could not be read.
    Read(io::Error),
}

impl From<MetaError> for Broken {
    fn from(error: MetaError) -> Self {
        Self::Meta(error)
    }
}

/// Whether to go on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Go {
    On,
    Stop,
}

/// Reads the metadata, and shows `visit` every entry as soon as it is complete: so what is below an entry comes before
/// it. If `visit` stops, there may be anything after that.
pub(super) fn read(
    from: &mut dyn Read,
    max_entries: usize,
    visit: &mut dyn FnMut(Entry) -> Result<Go, MetaError>,
) -> Result<Head, Broken> {
    let mut stream = Stream {
        bytes: Bytes::new(from),
        max_entries,
        entries: 0,
        open_bytes: 0,
    };
    stream.document(visit)
}

/// The bytes one after the other, of which the next one can be looked at.
struct Bytes<'r> {
    from: &'r mut dyn Read,
    buffer: Vec<u8>,
    at: usize,
    filled: usize,
    /// How many were there before those in the buffer, for messages.
    before: usize,
}

impl<'r> Bytes<'r> {
    fn new(from: &'r mut dyn Read) -> Self {
        Self {
            from,
            buffer: vec![0; 64 * 1024],
            at: 0,
            filled: 0,
            before: 0,
        }
    }

    fn peek(&mut self) -> Result<Option<u8>, Broken> {
        while self.at == self.filled {
            self.before += self.filled;
            self.at = 0;
            self.filled = match self.from.read(&mut self.buffer) {
                Ok(0) => {
                    self.filled = 0;
                    return Ok(None);
                }
                Ok(read) => read,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => 0,
                Err(error) => return Err(Broken::Read(error)),
            };
        }
        Ok(self.buffer.get(self.at).copied())
    }

    fn next(&mut self) -> Result<u8, Broken> {
        let byte = self.peek()?.ok_or_else(|| self.invalid("it ends early"))?;
        self.at += 1;
        Ok(byte)
    }

    /// The next one that is not a space.
    fn after_space(&mut self) -> Result<Option<u8>, Broken> {
        while let Some(byte) = self.peek()? {
            if !matches!(byte, b' ' | b'\t' | b'\r' | b'\n') {
                return Ok(Some(byte));
            }
            self.at += 1;
        }
        Ok(None)
    }

    fn expect(&mut self, wanted: u8) -> Result<(), Broken> {
        match self.after_space()? {
            Some(byte) if byte == wanted => {
                self.at += 1;
                Ok(())
            }
            _ => Err(self.invalid("something else is expected")),
        }
    }

    fn invalid(&self, why: &str) -> Broken {
        let at = self.before + self.at;
        let detail = format!("{why}, at byte {at}");
        Broken::Meta(MetaError::InvalidJson { detail })
    }
}

/// An entry that has begun and not ended.
#[derive(Debug, Default)]
struct Open {
    number: usize,
    parent: Option<usize>,
    json: Vec<u8>,
    children: Children,
    /// Whether the last thing that was read of it is its list, which is not at its end.
    is_in_list: bool,
}

/// Where the tree is read at the moment.
struct Position {
    /// The entries that are open, each in the list of the one before.
    open: Vec<Open>,
    /// Whether nothing was read yet of the list or the entry that was opened last.
    is_first: bool,
}

/// What comes after an item or a field.
enum Next {
    On,
    Stop,
    /// The end of the tree.
    End,
}

struct Stream<'r> {
    bytes: Bytes<'r>,
    max_entries: usize,
    entries: usize,
    open_bytes: usize,
}

type Visit<'v> = &'v mut dyn FnMut(Entry) -> Result<Go, MetaError>;

impl Stream<'_> {
    fn document(&mut self, visit: Visit<'_>) -> Result<Head, Broken> {
        self.skip_mark()?;
        if self.bytes.after_space()? != Some(b'{') {
            self.value(&mut Vec::new())?;
            self.end()?;
            return Err(MetaError::NotAnExport.into());
        }
        self.bytes.next()?;
        let mut head = Head::default();
        let mut is_first = true;
        while let Some(name) = self.field(is_first)? {
            is_first = false;
            if name != "files" || self.bytes.after_space()? != Some(b'[') {
                self.head_field(&name, &mut head)?;
                continue;
            }
            self.bytes.next()?;
            head.has_files = true;
            if self.tree(visit)? == Go::Stop {
                return Ok(head);
            }
        }
        self.end()?;
        Ok(head)
    }

    /// Passes over the mark that some editors put in front of a text.
    fn skip_mark(&mut self) -> Result<(), Broken> {
        if self.bytes.peek()? != Some(0xEF) {
            return Ok(());
        }
        for wanted in [0xEF, 0xBB, 0xBF] {
            if self.bytes.next()? != wanted {
                return Err(self.bytes.invalid("this is no text"));
            }
        }
        Ok(())
    }

    fn head_field(&mut self, name: &str, head: &mut Head) -> Result<(), Broken> {
        let mut value = Vec::new();
        self.value(&mut value)?;
        let value = self.text(value)?;
        match name {
            "formatVersion" => head.format_version = Some(value),
            "appVersion" => head.app_version = Some(value),
            _ => {}
        }
        Ok(())
    }

    fn end(&mut self) -> Result<(), Broken> {
        match self.bytes.after_space()? {
            None => Ok(()),
            Some(_) => Err(self.bytes.invalid("there is more after the end")),
        }
    }

    /// Everything in the list `files`, whose bracket was read. What is open is kept here, and not on the stack.
    fn tree(&mut self, visit: Visit<'_>) -> Result<Go, Broken> {
        let mut at = Position {
            open: Vec::new(),
            is_first: true,
        };
        loop {
            let next = match at.open.pop() {
                Some(entry) if !entry.is_in_list => self.in_entry(entry, &mut at, visit)?,
                above => self.in_list(above, &mut at, visit)?,
            };
            match next {
                Next::On => {}
                Next::Stop => return Ok(Go::Stop),
                Next::End => return Ok(Go::On),
            }
        }
    }

    /// The next item of the list of `above`, or of the one at the top, or its end.
    fn in_list(
        &mut self,
        above: Option<Open>,
        at: &mut Position,
        visit: Visit<'_>,
    ) -> Result<Next, Broken> {
        if !self.item(at.is_first)? {
            at.is_first = false;
            let Some(mut entry) = above else {
                return Ok(Next::End);
            };
            entry.is_in_list = false;
            at.open.push(entry);
            return Ok(Next::On);
        }
        let mut entry = self.begin(above.as_ref().map(|above| above.number))?;
        if let Some(mut above) = above {
            above.children = Children::Some;
            at.open.push(above);
        }
        at.is_first = self.bytes.after_space()? == Some(b'{');
        if at.is_first {
            self.bytes.next()?;
            at.open.push(entry);
            return Ok(Next::On);
        }
        entry.json.clear();
        self.value(&mut entry.json)?;
        self.close(entry, visit)
    }

    /// The next field of an entry, or its end.
    fn in_entry(
        &mut self,
        mut entry: Open,
        at: &mut Position,
        visit: Visit<'_>,
    ) -> Result<Next, Broken> {
        let name = self.field(at.is_first)?;
        at.is_first = false;
        let Some(name) = name else {
            entry.json.push(b'}');
            return self.close(entry, visit);
        };
        if name != CHILDREN {
            self.add_field(&mut entry, &name)?;
        } else if self.bytes.after_space()? == Some(b'[') {
            self.bytes.next()?;
            entry.is_in_list = true;
            at.is_first = true;
        } else {
            let mut value = Vec::new();
            self.value(&mut value)?;
            if value != b"null" {
                entry.children = Children::Malformed;
            }
        }
        at.open.push(entry);
        Ok(Next::On)
    }

    fn begin(&mut self, parent: Option<usize>) -> Result<Open, Broken> {
        let number = self.entries;
        if number >= self.max_entries {
            let limit = self.max_entries;
            return Err(MetaError::TooManyNotes { limit }.into());
        }
        self.entries += 1;
        Ok(Open {
            number,
            parent,
            json: vec![b'{'],
            ..Open::default()
        })
    }

    fn add_field(&mut self, entry: &mut Open, name: &str) -> Result<(), Broken> {
        let before = entry.json.len();
        if before > 1 {
            entry.json.push(b',');
        }
        let name = serde_json::Value::from(name).to_string();
        entry.json.extend_from_slice(name.as_bytes());
        entry.json.push(b':');
        self.value(&mut entry.json)?;
        self.open_bytes += entry.json.len() - before;
        if self.open_bytes > MAX_OPEN_BYTES {
            return Err(MetaError::TooManyDetails.into());
        }
        Ok(())
    }

    fn close(&mut self, entry: Open, visit: Visit<'_>) -> Result<Next, Broken> {
        self.open_bytes = self.open_bytes.saturating_sub(entry.json.len());
        let entry = Entry {
            number: entry.number,
            parent: entry.parent,
            json: self.text(entry.json)?,
            children: entry.children,
        };
        Ok(match visit(entry)? {
            Go::On => Next::On,
            Go::Stop => Next::Stop,
        })
    }

    fn text(&self, json: Vec<u8>) -> Result<String, Broken> {
        // Every text in it was checked.
        let json =
            String::from_utf8(json).map_err(|_error| self.bytes.invalid("this is no text"))?;
        Ok(repair(json))
    }

    /// The name of the next field of an object; `None` at its end, which is read.
    fn field(&mut self, is_first: bool) -> Result<Option<String>, Broken> {
        if self.bytes.after_space()? == Some(b'}') {
            self.bytes.next()?;
            return Ok(None);
        }
        if !is_first {
            self.bytes.expect(b',')?;
        }
        self.bytes.expect(b'"')?;
        let mut name = vec![b'"'];
        self.string(&mut name)?;
        self.bytes.expect(b':')?;
        let name = self.text(name)?;
        let name = serde_json::from_str(&name);
        name.map(Some)
            .map_err(|_error| self.bytes.invalid("this is no name"))
    }

    /// Whether another item of a list follows. The end of the list is read.
    fn item(&mut self, is_first: bool) -> Result<bool, Broken> {
        if self.bytes.after_space()? == Some(b']') {
            self.bytes.next()?;
            return Ok(false);
        }
        if !is_first {
            self.bytes.expect(b',')?;
        }
        Ok(true)
    }

    /// Copies a value, without the spaces in it.
    fn value(&mut self, to: &mut Vec<u8>) -> Result<(), Broken> {
        let start = to.len();
        // The brackets that are open.
        let mut depth = 0_usize;
        loop {
            let Some(byte) = self.bytes.after_space()? else {
                return Err(self.bytes.invalid("it ends early"));
            };
            match byte {
                b'"' => {
                    to.push(self.bytes.next()?);
                    self.string(to)?;
                }
                b'[' | b'{' => {
                    depth += 1;
                    if depth > MAX_NESTING {
                        let limit = MAX_NESTING;
                        return Err(MetaError::TooDeep { limit }.into());
                    }
                    to.push(self.bytes.next()?);
                }
                // Whether they belong together, and where a comma is, is looked at when somebody reads it.
                b']' | b'}' if depth > 0 => {
                    depth -= 1;
                    to.push(self.bytes.next()?);
                }
                b',' | b':' if depth > 0 => to.push(self.bytes.next()?),
                b']' | b'}' | b',' | b':' => {
                    return Err(self.bytes.invalid("a value is expected"));
                }
                _ => self.word(to)?,
            }
            if to.len() - start > MAX_OPEN_BYTES {
                return Err(MetaError::TooManyDetails.into());
            }
            if depth == 0 {
                return Ok(());
            }
        }
    }

    /// A number, or one of the words of JSON.
    fn word(&mut self, to: &mut Vec<u8>) -> Result<(), Broken> {
        let before = to.len();
        while let Some(byte) = self.bytes.peek()? {
            if !(byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'-' | b'.')) {
                break;
            }
            to.push(self.bytes.next()?);
            if to.len() - before > MAX_OPEN_BYTES {
                return Err(MetaError::TooManyDetails.into());
            }
        }
        if to.len() == before {
            return Err(self.bytes.invalid("a value is expected"));
        }
        Ok(())
    }

    /// The rest of a string whose first quote was read.
    fn string(&mut self, to: &mut Vec<u8>) -> Result<(), Broken> {
        let before = to.len();
        loop {
            let byte = self.bytes.next()?;
            to.push(byte);
            match byte {
                b'"' => break,
                b'\\' => to.push(self.bytes.next()?),
                _ => {}
            }
            if to.len() - before > MAX_OPEN_BYTES {
                return Err(MetaError::TooManyDetails.into());
            }
        }
        match std::str::from_utf8(to.get(before..).unwrap_or_default()) {
            Ok(_) => Ok(()),
            Err(_error) => Err(self.bytes.invalid("this is no text")),
        }
    }
}

#[cfg(test)]
#[path = "stream_tests.rs"]
mod tests;
