//! The page that documents the API. It is Swagger UI's own page, with Zettel's icon in its tab.
//!
//! What it shows is the document of the routes ([`crate::document`]) with what helps whoever reads it: a guide, the ways to
//! show who one is, an example for the bodies that are sent most, and the version of this build. A route that is not built
//! is not in it. The document in the repository has none of that, or it would change with every release.

mod examples;

use axum::Router;
use axum::http::header;
use axum::routing::get;
use serde_json::Value;
use utoipa::openapi::path::Operation;
use utoipa::openapi::security::{
    ApiKey, ApiKeyValue, Http, HttpAuthScheme, SecurityRequirement, SecurityScheme,
};
use utoipa::openapi::{OpenApi, RefOr};
use utoipa_swagger_ui::SwaggerUi;

use self::examples::EXAMPLES;
use crate::Config;
use crate::auth::SessionCookie;
use crate::meta::VERSION;
use crate::openapi::{is_built, operations_of};

/// How to begin, for somebody with a token and a shell. `{server}` in it is the address of this server.
const GUIDE: &str = include_str!("docs/guide.md");

/// The names of the two ways in the document.
const TOKEN: &str = "api_token";
const SESSION: &str = "session";

/// The addresses at which the page asks for the icon of its tab, and Zettel's icon in those sizes.
/// `mise run gen:icons` makes both files from the drawing of the UI.
const ICONS: [(&str, &[u8]); 2] = [
    (
        "/api/docs/favicon-16x16.png",
        include_bytes!("docs/favicon-16x16.png"),
    ),
    (
        "/api/docs/favicon-32x32.png",
        include_bytes!("docs/favicon-32x32.png"),
    ),
];

/// Swagger UI for `document`, at `/api/docs`. It has an icon of its own at the same two addresses, and an
/// address that is written out comes before the one that stands for all its files.
pub(crate) fn routes<S: Clone + Send + Sync + 'static>(
    document: OpenApi,
    config: &Config,
) -> Router<S> {
    let page: Router<S> = SwaggerUi::new("/api/docs")
        .url("/api/openapi.json", for_readers(document, config))
        .into();
    ICONS.into_iter().fold(page, |page, (path, png)| {
        let icon = move || async move { ([(header::CONTENT_TYPE, "image/png")], png) };
        page.route(path, get(icon))
    })
}

/// The document as this server shows it.
fn for_readers(mut document: OpenApi, config: &Config) -> OpenApi {
    VERSION.clone_into(&mut document.info.version);
    document.info.description = Some(GUIDE.replace("{server}", config.public_url.origin()));
    let components = document.components.get_or_insert_default();
    components.add_security_schemes_from_iter(ways_in(config));
    for item in document.paths.paths.values_mut() {
        for place in operations_of(item) {
            *place = place.take().filter(is_built).map(with_help);
        }
    }
    let paths = &mut document.paths.paths;
    paths.retain(|_, item| {
        let mut left = operations_of(item).into_iter();
        left.any(|it| it.is_some())
    });
    document
}

/// The ways to show who one is.
fn ways_in(config: &Config) -> [(&'static str, SecurityScheme); 2] {
    let mut token = Http::new(HttpAuthScheme::Bearer);
    token.bearer_format = Some("ztl_pat_…".to_owned());
    token.description = Some("An API token, from **Settings → API tokens**.".to_owned());
    let cookie = SessionCookie::for_url(&config.public_url).name();
    let who = "Somebody who has signed in with a browser.".to_owned();
    let session = ApiKeyValue::with_description(cookie, who);
    [
        (TOKEN, SecurityScheme::Http(token)),
        (SESSION, SecurityScheme::ApiKey(ApiKey::Cookie(session))),
    ]
}

/// A route with who may call it, by what it says itself, and with the example for its body.
fn with_help(mut operation: Operation) -> Operation {
    let said = |key: &str| {
        let extensions = operation.extensions.as_ref();
        extensions.and_then(|all| all.get(key)?.as_str().map(str::to_owned))
    };
    let ways: &'static [&'static str] =
        match (said("x-token").as_deref(), said("x-audience").as_deref()) {
            // Anybody may call it.
            (None, _) => &[],
            (Some("none"), _) => &[SESSION],
            (Some(_), Some("token")) => &[TOKEN],
            (Some(_), _) => &[TOKEN, SESSION],
        };
    let ways = ways.iter();
    let ways = ways.map(|way| SecurityRequirement::new::<_, [&str; 0], _>(*way, []));
    operation.security = Some(ways.collect());
    let id = operation.operation_id.as_deref();
    let example = EXAMPLES.iter().find(|(of, _)| Some(*of) == id);
    let example = example.and_then(|(_, json)| serde_json::from_str::<Value>(json).ok());
    if let (Some(example), Some(RefOr::T(body))) = (example, &mut operation.request_body)
        && let Some(RefOr::T(json)) = body.content.get_mut("application/json")
    {
        json.example = Some(example);
    }
    operation
}

#[cfg(test)]
mod tests {
    use zettel_ops::{AFTER, Audience, NEXT, Operation as Route, TokenNeed};

    use super::*;
    use crate::openapi::{catalog, document};

    fn shown() -> Value {
        let shown = for_readers(document(), &Config::for_tests());
        serde_json::to_value(shown).unwrap()
    }

    /// Whatever the guide tells somebody to ask for is there, at the address of this server.
    #[test]
    fn the_guide_is_short_and_leads_somewhere() {
        assert!(GUIDE.lines().count() <= 60);
        let document = shown();
        assert_eq!(document["info"]["version"], VERSION);
        let guide = document["info"]["description"].as_str().unwrap();
        assert!(!guide.contains("{server}"));
        let server = Config::for_tests().public_url.origin().to_owned();
        let asked: Vec<_> = guide.split(&server).skip(1).collect();
        assert!(asked.len() > 3, "{guide}");
        for asked in asked {
            let path = asked.split_whitespace().next().unwrap();
            let rest = path.strip_prefix("/api/").unwrap();
            let rest = rest.replace("PAGE", "{page_id}");
            let is_there = |it: &&Route| {
                let route = it.path.as_str().strip_prefix("/api/").unwrap();
                route == rest
                    || route.strip_prefix("workspaces/{workspace_id}/") == Some(rest.as_str())
            };
            let operations = catalog().unwrap().operations();
            assert!(operations.iter().any(|it| is_there(&it)), "{path}");
        }
    }

    /// A route refuses a name that it does not have, so whoever sends one that the guide made up gets no second part.
    #[test]
    fn the_guide_reads_long_lists_as_every_route_does() {
        let (_, lists) = GUIDE.split_once("### Long lists\n").unwrap();
        let (lists, _) = lists.split_once("\n###").unwrap();
        let operations = catalog().unwrap().operations();
        let named: Vec<_> = lists.split('`').skip(1).step_by(2).collect();
        assert!(named.contains(&AFTER), "{lists}");
        for name in named {
            let mut parameters = operations.iter().flat_map(|route| &route.parameters);
            let is_known = [NEXT, "null"].contains(&name) || parameters.any(|it| it.name == name);
            assert!(is_known, "{name}");
        }
    }

    /// By what the route says of itself, and nothing that is not built is shown.
    #[test]
    fn every_route_that_is_shown_says_who_may_call_it() {
        let document = shown();
        let schemes = &document["components"]["securitySchemes"];
        assert_eq!(schemes[TOKEN]["scheme"], "bearer");
        assert_eq!(schemes[SESSION]["name"], "zettel_session");
        let (mut shown, mut examples) = (0, 0);
        for operation in catalog().unwrap().operations() {
            let method = operation.method.to_string().to_lowercase();
            let route = &document["paths"][operation.path.as_str()][method];
            assert_eq!(route.is_object(), operation.is_built, "{}", operation.id);
            if !operation.is_built {
                continue;
            }
            shown += 1;
            let ways = route["security"].as_array().unwrap();
            let has = |name: &str| ways.iter().any(|way| way[name].is_array());
            let expected = match operation.token {
                TokenNeed::NotAsked => (false, false),
                TokenNeed::Refused => (false, true),
                TokenNeed::Read | TokenNeed::Write | TokenNeed::Full | TokenNeed::Admin => {
                    (true, operation.audience != Audience::Token)
                }
            };
            assert_eq!((has(TOKEN), has(SESSION)), expected, "{}", operation.id);
            let example = &route["requestBody"]["content"]["application/json"]["example"];
            examples += usize::from(!example.is_null());
        }
        assert!(shown > 100, "{shown}");
        assert_eq!(examples, EXAMPLES.len());
    }
}
