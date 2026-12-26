//! Asking the person at the terminal. Questions go to standard error, so they never end up in a result.

use std::io::{self, BufRead as _, IsTerminal as _, Read as _, Stdin, Write as _};

use rustix::termios::{
    LocalModes, OptionalActions, SpecialCodeIndex, Termios, tcgetattr, tcsetattr,
};

use crate::problem::Problem;
use crate::text::Clean;

/// Whether somebody can read a question and answer it.
pub(crate) fn is_there() -> bool {
    io::stdin().is_terminal() && io::stderr().is_terminal()
}

/// Asks something that only `y` or `yes` agrees to.
pub(crate) fn agrees(question: &str) -> Result<bool, Problem> {
    let mut answer = String::new();
    ask(&format!("{question} [y/N] "))
        .and_then(|()| io::stdin().lock().read_line(&mut answer))
        .map_err(Problem::here("cannot ask"))?;
    let answer = answer.trim();
    Ok(answer.eq_ignore_ascii_case("y") || answer.eq_ignore_ascii_case("yes"))
}

/// Asks for a secret, which is not shown.
pub(crate) fn secret(question: &str) -> Result<String, Problem> {
    let stdin = io::stdin();
    let hidden = Hidden::new(&stdin).map_err(Problem::here("cannot hide what is typed"))?;
    let typed = ask(&format!("{question} (not shown): ")).and_then(|()| typed(&stdin));
    drop(hidden);
    // The line break that was typed was not shown either.
    let _ = writeln!(io::stderr());
    match typed.map_err(Problem::here("cannot ask"))? {
        Some(secret) => Ok(secret),
        None => Err(Problem::Declined),
    }
}

fn ask(question: &str) -> io::Result<()> {
    let mut stderr = io::stderr().lock();
    stderr.write_all(Clean::lines(question).as_str().as_bytes())?;
    stderr.flush()
}

/// A terminal that shows nothing and hands over each key, until this is dropped. Ctrl-C is a key as
/// well then: as a signal it would end the program and leave the terminal like this.
struct Hidden<'a> {
    stdin: &'a Stdin,
    before: Termios,
}

impl<'a> Hidden<'a> {
    fn new(stdin: &'a Stdin) -> io::Result<Self> {
        let before = tcgetattr(stdin)?;
        let mut quiet = before.clone();
        quiet
            .local_modes
            .remove(LocalModes::ECHO | LocalModes::ICANON | LocalModes::ISIG);
        quiet.special_codes[SpecialCodeIndex::VMIN] = 1;
        quiet.special_codes[SpecialCodeIndex::VTIME] = 0;
        tcsetattr(stdin, OptionalActions::Now, &quiet)?;
        Ok(Self { stdin, before })
    }
}

impl Drop for Hidden<'_> {
    fn drop(&mut self) {
        let _ = tcsetattr(self.stdin, OptionalActions::Now, &self.before);
    }
}

/// Reads keys up to the end of the line. `None`: Ctrl-C, or Ctrl-D before anything else.
fn typed(stdin: &Stdin) -> io::Result<Option<String>> {
    let mut line = Vec::new();
    for key in stdin.lock().bytes() {
        match key? {
            b'\n' | b'\r' => break,
            0x03 => return Ok(None),
            0x04 if line.is_empty() => return Ok(None),
            0x04 => break,
            // Backspace takes a whole character, and Ctrl-U all of them.
            0x08 | 0x7f => while line.pop().is_some_and(|byte: u8| byte & 0xc0 == 0x80) {},
            0x15 => line.clear(),
            byte => line.push(byte),
        }
    }
    String::from_utf8(line).map(Some).map_err(io::Error::other)
}
