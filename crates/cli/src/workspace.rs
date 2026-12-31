//! Which workspace a command is about: the routes want its id, and people know its address.

use zettel_api::{IdText, SessionState};

use crate::client::{Client, GET_SESSION, GET_TOKEN};
use crate::credentials::Credential;
use crate::path::Segment;
use crate::problem::Problem;
use crate::profile::Target;

/// The id of the workspace of `target`. It asks the server only if it was given an address.
pub(crate) async fn id(
    client: &Client<'_>,
    target: &Target,
    credential: Option<&Credential>,
) -> Result<Segment, Problem> {
    let Some(workspace) = &target.workspace else {
        return Err(Problem::usage(
            "say which --workspace, by its address or its id",
        ));
    };
    if let Some(id) = IdText::Id.read(workspace) {
        return Ok(Segment::new(&id.to_string())?);
    }
    let unknown = || {
        Problem::usage(format!(
            "there is no workspace {workspace} for you at {}",
            target.server
        ))
    };
    match credential {
        None => Err(unknown()),
        // A token is for one workspace, so there is nothing to look for.
        Some(Credential::Token(_)) => {
            let ours = client.send(&GET_TOKEN, &[], &()).await?.workspace;
            if ours.slug.as_str() != workspace {
                return Err(Problem::usage(format!(
                    "the API token is for the workspace {}, not for {workspace}",
                    ours.slug.as_str()
                )));
            }
            Ok(Segment::new(&ours.id.0.to_string())?)
        }
        Some(Credential::Session(_)) => match client.send(&GET_SESSION, &[], &()).await? {
            SessionState::Authenticated { me } => {
                let mut all = me.workspaces.into_iter();
                let ours = all
                    .find(|it| it.slug.as_str() == workspace)
                    .ok_or_else(unknown)?;
                Ok(Segment::new(&ours.id.0.to_string())?)
            }
            SessionState::Anonymous | SessionState::SetupRequired => Err(Problem::SignedOut(
                "the session has ended: sign in again with `ztl login --password`".to_owned(),
            )),
        },
    }
}
