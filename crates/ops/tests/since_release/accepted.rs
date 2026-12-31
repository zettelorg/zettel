//! What works no more as it did in the last release, and why. Each is a line that the test prints, or its beginning: the
//! name of a type stands for all that is in it. Once a release is out, nothing is left here.

pub(crate) const ACCEPTED: &[(&[&str], &str)] = &[
    (
        &["change_public_link"],
        "it sent all that a link has, and so took back what somebody else had decided about it meanwhile. Only the web app \
         called it, which has `PATCH` now",
    ),
    (
        &["NotificationAbout(kind=page_mention).by(Person): gone"],
        "no server of a release makes a notification of this kind, and now that one is made it says with which program a \
         mention was written, as a comment does",
    ),
];
