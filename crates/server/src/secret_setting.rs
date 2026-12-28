//! Settings that are secret: each can also be the name of a file, so that it need not be in the environment.

use anyhow::{Context as _, bail, ensure};

/// A secret from the variable `name`, or from the file that `file_name` names. `None` if neither is set. What is wrong
/// is said without repeating either: somebody may have put the secret where the path belongs.
pub(crate) fn secret_setting(
    (name, secret): (&str, Option<String>),
    (file_name, file): (&str, Option<String>),
) -> anyhow::Result<Option<String>> {
    match (secret, file) {
        (Some(secret), None) => Ok(Some(without_line_break(&secret).to_owned())),
        (None, Some(file)) => secret_in(file_name, &file).map(Some),
        (Some(_), Some(_)) => bail!("set {name} or {file_name}, not both"),
        (None, None) => Ok(None),
    }
}

fn secret_in(name: &str, file: &str) -> anyhow::Result<String> {
    let text = std::fs::read_to_string(file)
        .with_context(|| format!("{name} does not name a file that can be read"))?;
    let secret = without_line_break(&text);
    ensure!(!secret.trim().is_empty(), "{name} names an empty file");
    Ok(secret.to_owned())
}

/// Files end with a line break that nobody sees, and so does a Secret of Kubernetes that was made from one.
fn without_line_break(text: &str) -> &str {
    let text = text.strip_suffix('\n').unwrap_or(text);
    text.strip_suffix('\r').unwrap_or(text)
}
