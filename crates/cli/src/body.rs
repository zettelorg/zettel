//! The body of a request, from the flags of its command or from a file. Nothing is filled in: what was not
//! said is asked for, and until then nothing is sent. The one exception is in `readers.rs`.

use clap::ArgMatches;
use serde_json::{Map, Value};
use zettel_ops::{Asked, Body, Catalog, Field, Kind, Need, Operation, SchemaRef, Schemas};

use crate::arguments::{BODY, Flag, Said, Secret, flag, flags, inside};
use crate::files;
use crate::lists::Lists;
use crate::problem::Problem;
use crate::question::{Detail, details};
use crate::terminal;

/// A body that has everything but its secrets.
#[derive(Debug, Clone)]
pub(crate) struct Draft {
    body: Option<Value>,
    hidden: Vec<Hidden>,
}

/// A value that must not be shown, and where to get it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Hidden {
    path: String,
    source: Source,
    secret: Secret,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Source {
    /// `-` is standard input.
    File(String),
    /// Whoever sits at the terminal types it.
    Person,
}

impl Draft {
    /// Checks everything that can be checked without asking for a secret.
    pub(crate) fn new(
        catalog: &Catalog,
        operation: &Operation,
        matches: &ArgMatches,
    ) -> Result<Self, Problem> {
        let (schemas, body) = (catalog.schemas(), &operation.body);
        let Body::Json(schema) = body else {
            return Ok(Self {
                body: None,
                hidden: Vec::new(),
            });
        };
        let flags = flags(schemas, body);
        if let Some(from) = matches.get_one::<String>(BODY) {
            return Self::whole(from, &flags, matches);
        }
        let mut reading = Reading {
            schemas,
            matches,
            flags: &flags,
            can_ask: terminal::is_there(),
            missing: Vec::new(),
            wrong: Vec::new(),
            hidden: Vec::new(),
        };
        let body = reading.object(schema, "");
        reading.finish(body, |id| {
            let list = Lists::new(catalog).of(id, operation).map(str::to_owned);
            list.map_or_else(String::new, |list| format!(" (`{list}` shows its id)"))
        })
    }

    fn whole(from: &str, flags: &[Flag], matches: &ArgMatches) -> Result<Self, Problem> {
        let extra = flags.iter().find_map(|it| said_by(it, matches));
        if let Some(extra) = extra {
            return Err(Problem::usage(format!(
                "--body is the whole body, so leave out {extra}"
            )));
        }
        let body = serde_json::from_str(&files::input(from)?)
            .map_err(|error| Problem::usage(format!("the body in {from} is not JSON: {error}")))?;
        Ok(Self {
            body: Some(body),
            hidden: Vec::new(),
        })
    }

    /// Whether the body has something to say in this field. `null` says nothing.
    pub(crate) fn says(&self, name: &str) -> bool {
        let said = self.body.as_ref().and_then(|body| body.get(name));
        said.is_some_and(|value| !value.is_null())
    }

    /// Puts a word into a field. What is no object has none, and the server says so.
    pub(crate) fn say(&mut self, name: &str, word: &str) {
        if let Some(Value::Object(body)) = &mut self.body {
            body.insert(name.to_owned(), word.into());
        }
    }

    /// What somebody has to know before they agree to send this. The secrets are not read yet.
    pub(crate) fn details(&self, schemas: &Schemas, body: &Body) -> Vec<Detail> {
        let given = self.body.as_ref();
        given.map_or_else(Vec::new, |it| details(&flags(schemas, body), it))
    }

    /// Reads or asks for the secrets, and returns the body as it is sent.
    pub(crate) fn complete(mut self) -> Result<Option<String>, Problem> {
        for hidden in std::mem::take(&mut self.hidden) {
            let value = hidden.read()?;
            if let Some(body) = &mut self.body {
                put(body, &hidden.path, value);
            }
        }
        Ok(self.body.map(|body| body.to_string()))
    }
}

impl Hidden {
    fn read(&self) -> Result<Value, Problem> {
        let text = match &self.source {
            Source::Person => {
                let question = self.path.replace(['_', '.'], " ");
                terminal::secret(&question, self.secret)?
            }
            Source::File(from) => files::secret(from)?,
        };
        match self.secret {
            Secret::Once | Secret::Twice => return Ok(Value::String(text)),
            Secret::Json => {}
        }
        // The error would say where, never what.
        let place =
            |error: serde_json::Error| format!("line {}, column {}", error.line(), error.column());
        serde_json::from_str(&text).map_err(|error| {
            Problem::usage(format!(
                "{} is not JSON: {}",
                flag(&self.path),
                place(error)
            ))
        })
    }
}

/// Replaces the value at a path that exists.
fn put(body: &mut Value, path: &str, value: Value) {
    let mut at = body;
    for name in path.split('.') {
        let Some(inner) = at.get_mut(name) else {
            return;
        };
        at = inner;
    }
    *at = value;
}

/// The flag that somebody wrote for this value.
fn said_by(flag: &Flag, matches: &ArgMatches) -> Option<String> {
    if flag.is_given(matches) {
        return Some(flag.name());
    }
    flag.none_name().filter(|_| flag.is_none(matches))
}

struct Reading<'a> {
    schemas: &'a Schemas,
    matches: &'a ArgMatches,
    flags: &'a [Flag],
    /// Whether a secret can be asked for later.
    can_ask: bool,
    missing: Vec<&'a Flag>,
    wrong: Vec<String>,
    hidden: Vec<Hidden>,
}

impl<'a> Reading<'a> {
    /// `hint` says where an id comes from.
    fn finish(
        mut self,
        body: Value,
        hint: impl Fn(&SchemaRef) -> String,
    ) -> Result<Draft, Problem> {
        let from_stdin = |it: &&Hidden| it.source == Source::File("-".to_owned());
        if self.hidden.iter().filter(from_stdin).count() > 1 {
            let why = "only one value can come from standard input".to_owned();
            self.wrong.push(why);
        }
        if !self.missing.is_empty() {
            let missing = self.missing.iter();
            let missing = missing.map(|it| it.how() + &it.id().map(&hint).unwrap_or_default());
            let missing: Vec<_> = missing.collect();
            self.wrong.push(format!("say {}", missing.join(", and ")));
        }
        if !self.wrong.is_empty() {
            return Err(Problem::Usage(self.wrong.join("; ")));
        }
        Ok(Draft {
            body: Some(body),
            hidden: self.hidden,
        })
    }

    fn object(&mut self, schema: &SchemaRef, within: &str) -> Value {
        let mut object = Map::new();
        let fields = self.schemas.fields(schema);
        for field in fields.into_iter().flat_map(|fields| fields.all) {
            let path = inside(within, &field.name);
            if self.belongs(&field, within, &path)
                && let Some(value) = self.value(&field, &path)
            {
                object.insert(field.name, value);
            }
        }
        Value::Object(object)
    }

    /// Whether the variant that was chosen has the field. If it does not, its flags are mistakes: whoever
    /// wrote them wants something else than they would get.
    fn belongs(&mut self, field: &Field, within: &str, path: &str) -> bool {
        let Asked::With { tag, words } = &field.asked else {
            return true;
        };
        let tag = inside(within, tag);
        let Some(word) = self.matches.get_one::<Value>(&tag) else {
            // Said already: the tag itself is missing.
            return false;
        };
        let word = word.as_str().unwrap_or_default();
        if words.contains(word) {
            return true;
        }
        if let Some(extra) = self.first_below(path) {
            self.wrong
                .push(format!("{extra} does not go with {} {word}", flag(&tag)));
        }
        false
    }

    /// The first flag that somebody wrote for the value at `path` or a part of it.
    fn first_below(&self, path: &str) -> Option<String> {
        let whole = self.flags.iter().find(|it| it.path == path);
        let whole = whole.and_then(|it| said_by(it, self.matches));
        whole.or_else(|| self.first_part(path))
    }

    /// The first flag that somebody wrote for a part of the value at `path`.
    fn first_part(&self, path: &str) -> Option<String> {
        let parts = inside(path, "");
        let mut parts = self.flags.iter().filter(|it| it.path.starts_with(&parts));
        parts.find_map(|it| said_by(it, self.matches))
    }

    /// `None`: it is left out, or something is wrong with it, which is written down.
    fn value(&mut self, field: &Field, path: &str) -> Option<Value> {
        let flag = self.flags.iter().find(|it| it.path == path)?;
        let is_none = flag.is_none(self.matches);
        let is_said = match flag.said {
            Said::Parts => self.first_part(path).is_some(),
            Said::Value(_) | Said::Several(_) | Said::Hidden(_) => flag.is_given(self.matches),
        };
        match (is_said, is_none, field.need) {
            (true, true, _) => {
                self.wrong.push(format!("say {}, not both", flag.how()));
                None
            }
            (false, true, _) => Some(Value::Null),
            (true, false, _) => self.said(field, flag, path),
            (false, false, Need::Nothing) => None,
            (false, false, Need::Value) => self.asked_for(field, flag, path),
            (false, false, Need::ValueOrNull) => {
                self.missing.push(flag);
                None
            }
        }
    }

    fn said(&mut self, field: &Field, flag: &Flag, path: &str) -> Option<Value> {
        match &flag.said {
            Said::Parts => self.parts(field, path),
            Said::Value(_) => self.matches.get_one::<Value>(path).cloned(),
            Said::Several(_) => {
                let several = self.matches.get_many::<Value>(path)?;
                Some(Value::Array(several.cloned().collect()))
            }
            Said::Hidden(secret) => {
                let from = self.matches.get_one::<Value>(path)?.as_str()?;
                Some(self.hide(path, *secret, Source::File(from.to_owned())))
            }
        }
    }

    /// Nobody said a value that is needed.
    fn asked_for(&mut self, field: &Field, flag: &'a Flag, path: &str) -> Option<Value> {
        match &flag.said {
            Said::Parts => self.parts(field, path),
            Said::Hidden(secret @ (Secret::Once | Secret::Twice)) if self.can_ask => {
                Some(self.hide(path, *secret, Source::Person))
            }
            Said::Value(_) | Said::Several(_) | Said::Hidden(_) => {
                self.missing.push(flag);
                None
            }
        }
    }

    fn parts(&mut self, field: &Field, path: &str) -> Option<Value> {
        let Kind::Fields(schema) = &field.kind else {
            return None;
        };
        Some(self.object(schema, path))
    }

    /// Keeps the place of a secret.
    fn hide(&mut self, path: &str, secret: Secret, source: Source) -> Value {
        self.hidden.push(Hidden {
            path: path.to_owned(),
            source,
            secret,
        });
        Value::Null
    }
}

#[cfg(test)]
#[path = "body_tests.rs"]
mod tests;
