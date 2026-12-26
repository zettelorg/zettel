use std::path::Path;

/// The numbers that code may write down: nothing, all, and the half that is part of the formula for
/// rarity.
const HARMLESS: [&str; 3] = ["0.0", "0.5", "1.0"];

/// The fractions in a line of code, without its comment.
fn fractions(line: &str) -> impl Iterator<Item = &str> {
    let code = line.split("//").next().unwrap_or_default();
    let numbers = code.split(|c: char| !(c.is_ascii_alphanumeric() || c == '.' || c == '_'));
    numbers.filter(|number| {
        let mut parts = number.splitn(2, '.');
        let is_digits = |part: Option<&str>| {
            part.is_some_and(|part| part.starts_with(|c: char| c.is_ascii_digit()))
        };
        is_digits(parts.next()) && is_digits(parts.next())
    })
}

/// Constants elsewhere that are no choice: how numbers are written.
const FACTS: [&str; 1] = ["GROUP"];

/// The name of the constant that a line gives a number.
fn named_number(line: &str) -> Option<&str> {
    let (_, constant) = line.split_once("const ")?;
    let (name, rest) = constant.split_once(':')?;
    let value = rest.split_once('=')?.1.trim_start();
    value
        .starts_with(|c: char| c.is_ascii_digit())
        .then_some(name)
}

fn weights(folder: &Path, found: &mut Vec<String>) {
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            weights(&path, found);
            continue;
        }
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if name == "constants.rs" || name.ends_with("tests.rs") || name == "testing.rs" {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap();
        let code = text.split("#[cfg(test)]").next().unwrap_or_default();
        for (at, line) in (1..).zip(code.lines()) {
            let weights = fractions(line).filter(|number| !HARMLESS.contains(number));
            let named = named_number(line).filter(|named| !FACTS.contains(named));
            found.extend(
                weights
                    .chain(named)
                    .map(|number| format!("{name}:{at}: {number}")),
            );
        }
    }
}

/// So that nobody adds a second place for them.
#[test]
fn no_other_module_holds_a_weight() {
    assert_eq!(
        fractions("a(0.25, 7) * x.0 + 1.5 // 2.5").collect::<Vec<_>>(),
        ["0.25", "1.5"]
    );
    assert_eq!(
        named_number("pub(crate) const MOST: usize = 7;"),
        Some("MOST")
    );
    let mut found = Vec::new();
    weights(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut found,
    );
    assert_eq!(found, [""; 0]);
}
