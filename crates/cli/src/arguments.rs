//! From the parameters and the body of a route to the arguments of its command.

use clap::builder::{PossibleValuesParser, StringValueParser, TypedValueParser as _, ValueParser};
use clap::{Arg, ArgAction, ArgMatches, parser::ValueSource};
use serde_json::Value;
use zettel_api::IdText;
use zettel_ops::{Asked, Body, Kind, Named, Need, Operation, Parameter, Place, SchemaRef, Schemas};

use crate::lists::Lists;

/// The parameter that comes from the profile.
pub(crate) const WORKSPACE: &str = "workspace_id";
/// Ids of our own arguments. No path in a body can look like them.
pub(crate) const BODY: &str = "@body";
pub(crate) const YES: &str = "@yes";
pub(crate) const ALL: &str = "@all";

/// How a value is said on the command line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Said {
    /// `--title TEXT`
    Value(Kind),
    /// `--ids ID --ids ID`
    Several(Kind),
    /// `--password-file FILE`, or typed without showing it. Never as an argument, which everybody on the
    /// machine can read.
    Hidden(Secret),
    /// Only by its parts, `--parent.in` and so on.
    Parts,
}

/// What a hidden value is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Secret {
    /// Typed once: a mistake is noticed at once, because the server refuses it.
    Once,
    /// A new password. Nobody would notice a mistake before the next time it is needed.
    Twice,
    /// JSON with a secret in it, which is only read from a file.
    Json,
}

/// The type of a password that somebody chooses.
const NEW_PASSWORD: &str = "NewPassword";

/// One value in the body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Flag {
    /// `parent.page_id`, as in the `field` of an error.
    pub(crate) path: String,
    pub(crate) said: Said,
    pub(crate) need: Need,
    pub(crate) asked: Asked,
    /// Whether it, or what it is in, is not always asked for.
    is_conditional: bool,
    help: String,
}

impl Flag {
    /// `--parent.page-id`, or `--password-file`.
    pub(crate) fn name(&self) -> String {
        let name = flag(&self.path);
        match self.said {
            Said::Hidden(_) => name + "-file",
            Said::Value(_) | Said::Several(_) | Said::Parts => name,
        }
    }

    /// `--no-icon`, for a value that may be null.
    pub(crate) fn none_name(&self) -> Option<String> {
        let name = || format!("--no-{}", dashed(&self.path));
        (self.need == Need::ValueOrNull).then(name)
    }

    fn none_id(&self) -> String {
        format!("@no {}", self.path)
    }

    pub(crate) fn is_given(&self, matches: &ArgMatches) -> bool {
        self.said != Said::Parts && is_given(matches, &self.path)
    }

    pub(crate) fn is_none(&self, matches: &ArgMatches) -> bool {
        self.need == Need::ValueOrNull && is_given(matches, &self.none_id())
    }

    /// `<first|last>`, what stands after the flag.
    fn placeholder(&self) -> String {
        match &self.said {
            Said::Value(kind) | Said::Several(kind) => placeholder(kind, &self.path),
            Said::Hidden(_) => "FILE".to_owned(),
            Said::Parts => String::new(),
        }
    }

    /// The flag as a person has to say it: `--icon <ICON> or --no-icon`.
    pub(crate) fn how(&self) -> String {
        let value = match &self.said {
            Said::Parts => format!("{}.…", self.name()),
            Said::Value(_) | Said::Several(_) | Said::Hidden(_) => {
                format!("{} <{}>", self.name(), self.placeholder())
            }
        };
        match self.none_name() {
            Some(none) => format!("{value} or {none}"),
            None => value,
        }
    }

    fn usage(&self) -> String {
        let how = self.how().replace(" or --no-", " | --no-");
        let how = match self.said {
            Said::Several(_) => format!("{how}..."),
            Said::Value(_) | Said::Hidden(_) | Said::Parts => how,
        };
        if self.is_conditional || self.need == Need::Nothing {
            format!("[{how}]")
        } else if self.need == Need::ValueOrNull {
            format!("({how})")
        } else {
            how
        }
    }

    /// The type of the id that it takes.
    pub(crate) fn id(&self) -> Option<&SchemaRef> {
        match &self.said {
            Said::Value(Kind::Id(of)) | Said::Several(Kind::Id(of)) => Some(of),
            Said::Value(_) | Said::Several(_) | Said::Hidden(_) | Said::Parts => None,
        }
    }

    fn help(&self, list: Option<&str>) -> String {
        let help = one_line(&self.help);
        let help = list.map_or(help.clone(), |list| format!("{help} `{list}` shows its id"));
        let help = match self.said {
            Said::Hidden(_) => {
                format!("{help} From a file, or - for standard input. Asked for if left out")
            }
            Said::Value(_) | Said::Several(_) | Said::Parts => help,
        };
        match &self.asked {
            Asked::Always => help,
            Asked::With { tag, words } => {
                let words: Vec<_> = words.iter().map(String::as_str).collect();
                format!(
                    "{help} [with {} {}]",
                    flag(&self.beside(tag)),
                    words.join("|")
                )
            }
        }
        .trim()
        .to_owned()
    }

    /// The path of another field of the same object.
    fn beside(&self, name: &str) -> String {
        match self.path.rsplit_once('.') {
            Some((object, _)) => format!("{object}.{name}"),
            None => name.to_owned(),
        }
    }

    fn arguments(&self, list: Option<&str>) -> impl Iterator<Item = Arg> {
        let value = match &self.said {
            Said::Value(kind) => Some(self.argument(kind, list)),
            Said::Several(kind) => Some(self.argument(kind, list).action(ArgAction::Append)),
            Said::Hidden(_) => Some(self.argument(&Kind::Text, None)),
            Said::Parts => None,
        };
        let none = self.none_name().map(|name| {
            let about = format!("Nothing for {}", flag(&self.path));
            let name = name.trim_start_matches("--").to_owned();
            let none = Arg::new(self.none_id()).long(name).help(about);
            none.action(ArgAction::SetTrue)
        });
        value.into_iter().chain(none)
    }

    fn argument(&self, kind: &Kind, list: Option<&str>) -> Arg {
        Arg::new(self.path.clone())
            .long(self.name().trim_start_matches("--").to_owned())
            .value_name(self.placeholder())
            .value_parser(parser(kind))
            .hide_possible_values(true)
            .help(self.help(list))
    }
}

/// Whether somebody wrote the argument with this id.
fn is_given(matches: &ArgMatches, id: &str) -> bool {
    matches.value_source(id) == Some(ValueSource::CommandLine)
}

/// The flag for a path in the body, which is also the path in the `field` of an error.
pub(crate) fn flag(path: &str) -> String {
    format!("--{}", dashed(path))
}

fn dashed(path: &str) -> String {
    path.replace('_', "-")
}

/// Every flag of a body, those of an object right after it, and what decides about others first.
pub(crate) fn flags(schemas: &Schemas, body: &Body) -> Vec<Flag> {
    let mut all = Vec::new();
    if let Body::Json(schema) = body {
        let whole = Within {
            path: "",
            help: "",
            is_optional: false,
        };
        collect(schemas, schema, &whole, &mut all);
    }
    all
}

/// The object that fields are collected from.
struct Within<'a> {
    path: &'a str,
    help: &'a str,
    /// Whether it may be missing.
    is_optional: bool,
}

fn collect(schemas: &Schemas, schema: &SchemaRef, within: &Within<'_>, all: &mut Vec<Flag>) {
    let Some(mut fields) = schemas.fields(schema) else {
        return;
    };
    let tag = fields.tag.take();
    // An older `ztl` said it that way.
    fields.all.retain(|field| !field.is_deprecated);
    fields.all.sort_by_key(|field| {
        (
            Some(&field.name) != tag.as_ref(),
            field.asked != Asked::Always,
        )
    });
    for field in fields.all {
        let path = inside(within.path, &field.name);
        let is_conditional = within.is_optional || field.asked != Asked::Always;
        // An object has no flag that could show its help, so the one that decides about it does.
        let help = match (field.help.as_str(), Some(&field.name) == tag.as_ref()) {
            ("", true) => within.help,
            (own, _) => own,
        };
        let inner = match &field.kind {
            Kind::Fields(schema) => Some(schema.clone()),
            Kind::Words(_)
            | Kind::Id(_)
            | Kind::Secret
            | Kind::Text
            | Kind::Integer
            | Kind::Number
            | Kind::Boolean
            | Kind::List(_)
            | Kind::Json { .. } => None,
        };
        let is_optional = is_conditional || field.need != Need::Value;
        all.push(Flag {
            path: path.clone(),
            said: match (said(field.kind), field.of) {
                (Said::Hidden(Secret::Once), Some(of)) if of.name() == NEW_PASSWORD => {
                    Said::Hidden(Secret::Twice)
                }
                (said, _) => said,
            },
            need: field.need,
            asked: field.asked,
            is_conditional,
            help: help.to_owned(),
        });
        if let Some(schema) = inner {
            let within = Within {
                path: &path,
                help: &field.help,
                is_optional,
            };
            collect(schemas, &schema, &within, all);
        }
    }
}

/// The path of a field of the object at `within`.
pub(crate) fn inside(within: &str, name: &str) -> String {
    if within.is_empty() {
        name.to_owned()
    } else {
        format!("{within}.{name}")
    }
}

fn said(kind: Kind) -> Said {
    match kind {
        Kind::Secret => Said::Hidden(Secret::Once),
        Kind::Json { has_secret: true } => Said::Hidden(Secret::Json),
        Kind::Fields(_) => Said::Parts,
        Kind::List(items) => match *items {
            // A secret in a list has no flag of its own, so the list is one value.
            Kind::Secret | Kind::Json { has_secret: true } => Said::Hidden(Secret::Json),
            Kind::Fields(_) | Kind::List(_) => Said::Several(Kind::Json { has_secret: false }),
            simple @ (Kind::Words(_)
            | Kind::Id(_)
            | Kind::Text
            | Kind::Integer
            | Kind::Number
            | Kind::Boolean
            | Kind::Json { has_secret: false }) => Said::Several(simple),
        },
        Kind::Words(_)
        | Kind::Id(_)
        | Kind::Text
        | Kind::Integer
        | Kind::Number
        | Kind::Boolean
        | Kind::Json { has_secret: false } => Said::Value(kind),
    }
}

/// The arguments of a command, without those of the whole program.
pub(crate) fn arguments(schemas: &Schemas, lists: &Lists, operation: &Operation) -> Vec<Arg> {
    let parameters = operation
        .parameters
        .iter()
        .filter(|it| it.name != WORKSPACE);
    let list = |id: &SchemaRef| lists.of(id, operation);
    let mut all: Vec<Arg> = parameters.map(|it| parameter(schemas, &list, it)).collect();
    for flag in flags(schemas, &operation.body) {
        all.extend(flag.arguments(flag.id().and_then(list)));
    }
    all
}

fn parameter<'l>(
    schemas: &Schemas,
    list: &impl Fn(&SchemaRef) -> Option<&'l str>,
    parameter: &Parameter,
) -> Arg {
    let (schema, is_list) = match &parameter.value {
        Named::One(schema) => (schema, false),
        Named::List(schema) => (schema, true),
    };
    let kind = schemas.kind(schema);
    let argument = Arg::new(parameter.name.clone())
        .value_name(placeholder(&kind, &parameter.name))
        .value_parser(parser(&kind))
        .help(parameter_help(&kind, list, parameter));
    match parameter.place {
        Place::Path => argument.required(true),
        Place::Query if is_list => argument
            .long(dashed(&parameter.name))
            .action(ArgAction::Append),
        Place::Query => argument.long(dashed(&parameter.name)),
    }
}

fn parameter_help<'l>(
    kind: &Kind,
    list: &impl Fn(&SchemaRef) -> Option<&'l str>,
    parameter: &Parameter,
) -> String {
    let help = one_line(&parameter.description);
    let help = if parameter.is_deprecated {
        format!("Deprecated. {help}")
    } else {
        help
    };
    match kind {
        // One in the query says itself where it comes from.
        Kind::Id(of) if parameter.place == Place::Path => {
            let id = match list(of) {
                Some(list) => format!("Its id, which `{list}` shows"),
                None => "Its id".to_owned(),
            };
            match IdText::of(of.name()) {
                IdText::Id => id,
                IdText::IdOrAddress => format!("{id}, or its address in the app"),
            }
        }
        Kind::Id(_)
        | Kind::Words(_)
        | Kind::Secret
        | Kind::Text
        | Kind::Integer
        | Kind::Number
        | Kind::Boolean
        | Kind::Fields(_)
        | Kind::List(_)
        | Kind::Json { .. } => help,
    }
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// How a query parameter is said.
pub(crate) fn parameter_how(schemas: &Schemas, parameter: &Parameter) -> String {
    let (Named::One(schema) | Named::List(schema)) = &parameter.value;
    let placeholder = placeholder(&schemas.kind(schema), &parameter.name);
    match parameter.place {
        Place::Path => format!("<{placeholder}>"),
        Place::Query => format!("{} <{placeholder}>", flag(&parameter.name)),
    }
}

/// `groups add-member <GROUP> <USER>`: what a command takes, in the order in which help shows it.
pub(crate) fn usage(schemas: &Schemas, operation: &Operation) -> String {
    let mut words = vec![operation.group.as_str().to_owned(), operation.verb.clone()];
    for parameter in operation
        .parameters
        .iter()
        .filter(|it| it.name != WORKSPACE)
    {
        let how = parameter_how(schemas, parameter);
        let how = match parameter.value {
            Named::One(_) => how,
            Named::List(_) => format!("{how}..."),
        };
        words.push(if parameter.required {
            how
        } else {
            format!("[{how}]")
        });
    }
    let flags = flags(schemas, &operation.body);
    let shown = flags
        .iter()
        .filter(|it| it.said != Said::Parts || it.need == Need::ValueOrNull);
    words.extend(shown.map(Flag::usage));
    words.join(" ")
}

/// What stands for a value: its words, what it is the id of, or its name.
fn placeholder(kind: &Kind, path: &str) -> String {
    let name = path.rsplit('.').next().unwrap_or(path);
    match kind {
        Kind::Words(words) => words.join("|"),
        Kind::Boolean => "true|false".to_owned(),
        Kind::Json { .. } => "JSON".to_owned(),
        Kind::Id(_) => name.strip_suffix("_id").unwrap_or("id").to_uppercase(),
        Kind::Secret
        | Kind::Text
        | Kind::Integer
        | Kind::Number
        | Kind::Fields(_)
        | Kind::List(_) => name.to_uppercase(),
    }
}

/// Reads one argument as the JSON that it stands for.
fn parser(kind: &Kind) -> ValueParser {
    match kind {
        Kind::Words(words) => PossibleValuesParser::new(words.clone())
            .map(Value::String)
            .into(),
        Kind::Id(of) => id(IdText::of(of.name())),
        Kind::Integer => ValueParser::new(|text: &str| text.parse::<i64>().map(Value::from)),
        Kind::Number => ValueParser::new(|text: &str| text.parse().map(Value::Number)),
        Kind::Boolean => ValueParser::new(|text: &str| text.parse().map(Value::Bool)),
        Kind::Json { .. } => ValueParser::new(|text: &str| serde_json::from_str::<Value>(text)),
        Kind::Secret | Kind::Text | Kind::Fields(_) | Kind::List(_) => {
            StringValueParser::new().map(Value::String).into()
        }
    }
}

/// What the server is sent is the id in its own form, whatever was given: an older one takes no other.
fn id(how: IdText) -> ValueParser {
    ValueParser::new(move |text: &str| {
        let id = how.read(text).ok_or(how.wanted())?;
        Ok::<_, &'static str>(Value::from(id.to_string()))
    })
}

/// The way to say what the server calls `field`, if this command has it.
pub(crate) fn how_to_say(schemas: &Schemas, operation: &Operation, field: &str) -> Option<String> {
    let parameter = operation.parameters.iter().find(|it| it.name == field);
    match parameter {
        Some(workspace) if workspace.name == WORKSPACE => Some("--workspace".to_owned()),
        Some(parameter) if parameter.place == Place::Path => {
            Some(parameter_how(schemas, parameter))
        }
        Some(parameter) => Some(flag(&parameter.name)),
        None => {
            let flags = flags(schemas, &operation.body).into_iter();
            flags
                .into_iter()
                .find(|it| it.path == field)
                .map(|it| it.name())
        }
    }
}
