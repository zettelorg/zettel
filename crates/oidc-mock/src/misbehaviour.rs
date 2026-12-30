use serde_json::Value;

/// One rule to break. Several can be broken at once. Those about claims, headers and signatures
/// affect ID tokens and logout tokens alike.
#[derive(Debug, Clone, PartialEq)]
pub enum Misbehaviour {
    /// Every endpoint answers 503.
    Down,
    /// One endpoint is in trouble.
    At(Endpoint, Trouble),
    /// The discovery document says this. `null` is as good as a missing field.
    Discovery(&'static str, Value),
    /// The key set is this document.
    KeySet(Value),
    /// The callback names this issuer. A well-behaved one names none, like authentik.
    CallbackIssuer(String),
    /// Userinfo says this about everyone.
    Userinfo(&'static str, Value),
    /// The token answer says this.
    TokenAnswer(&'static str, Value),
    /// The token endpoint refuses, and repeats all it was sent in the `error`.
    EchoedRequest,
    /// Refresh tokens are given and never taken: `invalid_grant`, as authentik says while the grant type is not among
    /// those of its provider. They stay good.
    RefusesToRefresh,

    /// The token endpoint does all that it is asked for, and its answer never comes.
    LosesTheAnswer,

    /// Tokens have this claim.
    Claim(&'static str, Value),
    /// Tokens lack this claim.
    NoClaim(&'static str),
    /// ID tokens carry the nonce of somebody else's sign-in.
    WrongNonce,
    /// Tokens have this header.
    Header(&'static str, Value),
    /// Tokens say `alg: none` and have no signature.
    NoneAlgorithm,
    /// Tokens are signed with the client secret as an HMAC key, as authentik does while no signing
    /// key is chosen.
    SignedWithClientSecret,
    /// Tokens are signed with the bytes of the public key as an HMAC key, under that key's name.
    SignedWithPublicKey,
    /// Tokens name the right key, but another one signed them.
    ForeignKey,
    /// The claims change after signing.
    ChangedPayload,
    /// Tokens have five parts, like encrypted ones.
    Encrypted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Endpoint {
    Discovery,
    Keys,
    Token,
    Userinfo,
}

/// What an endpoint does instead of its job.
#[derive(Debug, Clone, PartialEq)]
pub enum Trouble {
    /// Answers with this status and body.
    Status(u16, String),
    /// Redirects to the discovery document.
    Redirect,
    /// Sends more than anybody should read.
    TooLarge,
    /// Accepts the request and never answers.
    Hangs,
    /// Answers properly, this many seconds late.
    Late(u64),
    /// Answers properly, once [`crate::MockProvider::let_go`] lets it: a door that the test holds shut. The request is
    /// counted when it comes, so a test sees that it waits there.
    Held,
}
