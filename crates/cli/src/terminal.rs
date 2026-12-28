//! Asking the person at the terminal. Questions go to standard error, so they never end up in a result.

use std::io::{self, BufRead as _, IsTerminal as _, Read as _, Write as _};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use rustix::termios::{
    LocalModes, OptionalActions, SpecialCodeIndex, Termios, tcgetattr, tcsetattr,
};

use tokio::sync::Notify;

use crate::arguments::Secret;
use crate::output::note;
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

/// Asks for one line that is shown while it is typed.
pub(crate) fn line(question: &str) -> Result<String, Problem> {
    let mut answer = String::new();
    ask(&format!("{question}: "))
        .and_then(|()| io::stdin().lock().read_line(&mut answer))
        .map_err(Problem::here("cannot ask"))?;
    Ok(answer.trim().to_owned())
}

/// Asks for a secret, which is not shown. A new password is asked for until it was typed twice alike.
pub(crate) fn secret(question: &str, kind: Secret) -> Result<String, Problem> {
    loop {
        let typed = hidden(question)?;
        match kind {
            Secret::Once | Secret::Json => return Ok(typed),
            Secret::Twice if hidden(&format!("{question} again"))? == typed => return Ok(typed),
            Secret::Twice => note("Those two are not the same. Once more, from the beginning."),
        }
    }
}

/// One line that is not shown, asked for until it is text and nothing else.
fn hidden(question: &str) -> Result<String, Problem> {
    loop {
        let quiet = Hidden::new().map_err(Problem::here("cannot hide what is typed"))?;
        let typed = ask(&format!("{question} (not shown): ")).and_then(|()| typed());
        drop(quiet);
        // The line break that was typed was not shown either.
        let _ = writeln!(io::stderr());
        match typed.map_err(Problem::here("cannot ask"))? {
            Typed::Text(text) => return Ok(text),
            Typed::NoText => note("There was a key in it that is no character. Once more."),
            Typed::Cancelled => return Err(Problem::Declined),
        }
    }
}

fn ask(question: &str) -> io::Result<()> {
    let mut stderr = io::stderr().lock();
    stderr.write_all(Clean::lines(question).without_tokens().as_str().as_bytes())?;
    stderr.flush()
}

/// Says that something is about to be hidden, for whoever waits for signals.
pub(crate) static HIDES: Notify = Notify::const_new();

/// Set once somebody waits for them. A signal that came before that would end the program with nothing put back.
pub(crate) static LISTENS: OnceLock<()> = OnceLock::new();

/// What the terminal was like before something was hidden. Whoever ends the program needs it too.
static BEFORE: Mutex<Option<Termios>> = Mutex::new(None);

/// A terminal that shows nothing and hands over each key, until this is dropped. Ctrl-C is a key as
/// well then: as a signal it would end the program and leave the terminal like this.
struct Hidden;

impl Hidden {
    fn new() -> io::Result<Self> {
        let stdin = io::stdin();
        let before = tcgetattr(&stdin)?;
        let mut quiet = before.clone();
        quiet
            .local_modes
            .remove(LocalModes::ECHO | LocalModes::ICANON | LocalModes::ISIG);
        quiet.special_codes[SpecialCodeIndex::VMIN] = 1;
        quiet.special_codes[SpecialCodeIndex::VTIME] = 0;
        HIDES.notify_one();
        LISTENS.wait();
        *kept() = Some(before);
        tcsetattr(&stdin, OptionalActions::Now, &quiet)?;
        Ok(Self)
    }
}

impl Drop for Hidden {
    fn drop(&mut self) {
        restore();
    }
}

fn kept() -> MutexGuard<'static, Option<Termios>> {
    BEFORE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Makes the terminal show again what is typed, if it does not.
pub(crate) fn restore() {
    if let Some(before) = kept().take() {
        let _ = tcsetattr(io::stdin(), OptionalActions::Now, &before);
    }
}

enum Typed {
    Text(String),
    /// Arrows, Ctrl-Z and the like, which send control characters.
    NoText,
    /// Ctrl-C, or Ctrl-D before anything else.
    Cancelled,
}

/// Reads keys up to the end of the line.
fn typed() -> io::Result<Typed> {
    let mut line = Vec::new();
    let mut keys = io::stdin().lock().bytes();
    loop {
        // The terminal is gone.
        let Some(key) = keys.next() else {
            return Ok(Typed::Cancelled);
        };
        match key? {
            b'\n' | b'\r' => break,
            0x03 => return Ok(Typed::Cancelled),
            0x04 if line.is_empty() => return Ok(Typed::Cancelled),
            0x04 => break,
            // Backspace takes a whole character, and Ctrl-U all of them.
            0x08 | 0x7f => while line.pop().is_some_and(|byte: u8| byte & 0xc0 == 0x80) {},
            0x15 => line.clear(),
            byte => line.push(byte),
        }
    }
    let text = String::from_utf8(line).ok();
    let text = text.filter(|text| !text.contains(char::is_control));
    Ok(text.map_or(Typed::NoText, Typed::Text))
}
