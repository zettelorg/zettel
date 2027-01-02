//! Reading a table in the way that RFC 4180 says, and every spreadsheet writes.

/// The rows of a table, each with its cells. A quote that nobody has closed goes on to the end.
pub(super) fn rows(text: &str) -> Rows<'_> {
    Rows {
        rest: text.strip_prefix('\u{FEFF}').unwrap_or(text),
    }
}

#[derive(Debug)]
pub(super) struct Rows<'t> {
    rest: &'t str,
}

enum After {
    Cell,
    Row,
}

impl Rows<'_> {
    fn cell(&mut self) -> (String, After) {
        let mut cell = String::new();
        if let Some(mut quoted) = self.rest.strip_prefix('"') {
            loop {
                let Some((inside, after)) = quoted.split_once('"') else {
                    cell.push_str(quoted);
                    self.rest = "";
                    break;
                };
                cell.push_str(inside);
                match after.strip_prefix('"') {
                    Some(after) => {
                        cell.push('"');
                        quoted = after;
                    }
                    None => {
                        self.rest = after;
                        break;
                    }
                }
            }
        }
        let end = self.rest.find([',', '\n']).unwrap_or(self.rest.len());
        let (plain, after) = self.rest.split_at(end);
        cell.push_str(plain.strip_suffix('\r').unwrap_or(plain));
        self.rest = after.get(1..).unwrap_or_default();
        let after = match after.starts_with(',') {
            true => After::Cell,
            false => After::Row,
        };
        (cell, after)
    }
}

impl Iterator for Rows<'_> {
    type Item = Vec<String>;

    fn next(&mut self) -> Option<Vec<String>> {
        if self.rest.is_empty() {
            return None;
        }
        let mut row = Vec::new();
        loop {
            let (cell, after) = self.cell();
            row.push(cell);
            if matches!(after, After::Row) {
                return Some(row);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_table_is_read_as_it_was_written() {
        let of = |text: &str| rows(text).collect::<Vec<_>>();
        assert_eq!(
            of("\u{FEFF}Name,Note\r\n\"a, \"\"b\"\"\",\"one\r\ntwo\"\r\nc,\r\n"),
            [
                vec!["Name", "Note"],
                vec!["a, \"b\"", "one\r\ntwo"],
                vec!["c", ""]
            ]
        );
        assert_eq!(of("a\n\nb"), [["a"], [""], ["b"]]);
        assert_eq!(of("a,\"b\nc"), [["a", "b\nc"]]);
        assert_eq!(of("\"a\"b,c"), [["ab", "c"]]);
        assert!(of("").is_empty());
    }
}
