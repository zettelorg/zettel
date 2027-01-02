//! What works no more as it did in the last release, and why. Each is a line that the test prints, or its beginning: the
//! name of a type stands for all that is in it. Once a release is out, nothing is left here.

pub(crate) const ACCEPTED: &[(&[&str], &str)] = &[(
    &["PublicLinkPage(kind=page).ending"],
    "it said whether an admin may end a link, which they always may now. Only the web app asks for this list: no token opens it",
)];
