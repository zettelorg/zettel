//! The outside of a signed token: its three parts, its header and its signature.

use base64::Engine as _;
use base64::prelude::BASE64_URL_SAFE_NO_PAD;

use crate::Error;
use crate::keys::{Algorithm, Key};
use crate::object::Object;

/// The longest token that is looked at.
const MAX_TOKEN: usize = 64 * 1024;

/// A token whose signature was not checked yet. It gives nothing away but why it cannot be used.
pub(crate) struct Unverified<'a> {
    algorithm: Algorithm,
    key_id: Option<String>,
    kind: Option<String>,
    signed: &'a str,
    payload: Vec<u8>,
    signature: Vec<u8>,
}

/// What a key of the provider has signed. Only [`Unverified::verify`] makes one.
pub(crate) struct Verified {
    kind: Option<String>,
    payload: Vec<u8>,
}

/// Why no key made a token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NotSigned {
    /// The key it names is not in the set, or it names none and several would fit.
    UnknownKey,
    WrongSignature,
}

impl<'a> Unverified<'a> {
    pub(crate) fn parse(token: &'a str) -> Result<Self, Error> {
        let (signed, payload, signature) = split(token)?;
        let header = signed.split_once('.').map_or("", |(header, _)| header);
        let header = Object::read("a token's header", &decode(header)?)?;
        check_extensions(&header)?;
        Ok(Self {
            algorithm: accepted_algorithm(&header)?,
            key_id: header.optional_text("kid")?.map(str::to_owned),
            kind: header.optional_text("typ")?.map(str::to_owned),
            signed,
            payload: decode(payload)?,
            signature: decode(signature)?,
        })
    }

    /// Finds the key and checks the signature. The header only helps to find the key among those of
    /// the provider; how the signature is checked depends on the key alone.
    pub(crate) fn verify(&self, keys: &[Key]) -> Result<Verified, NotSigned> {
        let key = self.key(keys).ok_or(NotSigned::UnknownKey)?;
        if !key.signed(self.signed.as_bytes(), &self.signature) {
            return Err(NotSigned::WrongSignature);
        }
        Ok(Verified {
            kind: self.kind.clone(),
            payload: self.payload.clone(),
        })
    }

    /// The one key that fits. If several do, guessing between them would be wrong.
    fn key<'k>(&self, keys: &'k [Key]) -> Option<&'k Key> {
        let mut fitting = keys.iter().filter(|key| self.fits(key));
        let first = fitting.next()?;
        fitting.next().is_none().then_some(first)
    }

    fn fits(&self, key: &Key) -> bool {
        let named = self.key_id.is_none() || self.key_id.as_deref() == key.id();
        named && self.algorithm == key.algorithm()
    }
}

impl Verified {
    /// The `typ` of the header, which tells tokens of different kinds apart.
    pub(crate) fn kind(&self) -> Option<&str> {
        self.kind.as_deref()
    }

    pub(crate) fn payload(&self) -> &[u8] {
        &self.payload
    }
}

/// The signed text (the first two parts), the payload in it, and the signature.
fn split(token: &str) -> Result<(&str, &str, &str), Error> {
    if token.len() > MAX_TOKEN {
        return Err(Error::invalid("a token is too long"));
    }
    if token.split('.').count() == 5 {
        return Err(Error::invalid(
            "its tokens are encrypted: remove the encryption key of this provider",
        ));
    }
    let not_three = || Error::invalid("a token does not have three parts");
    let (signed, signature) = token.rsplit_once('.').ok_or_else(not_three)?;
    let (header, payload) = signed.split_once('.').ok_or_else(not_three)?;
    if header.contains('.') || payload.contains('.') {
        return Err(not_three());
    }
    Ok((signed, payload, signature))
}

fn decode(part: &str) -> Result<Vec<u8>, Error> {
    BASE64_URL_SAFE_NO_PAD
        .decode(part)
        .ok()
        .ok_or_else(|| Error::invalid("a token is not base64url"))
}

fn accepted_algorithm(header: &Object) -> Result<Algorithm, Error> {
    let name = header.text("alg")?;
    if name.starts_with("HS") {
        return Err(Error::invalid(
            "its tokens are signed with the client secret: choose a signing key for this provider",
        ));
    }
    Algorithm::named(name)
        .ok_or_else(|| Error::invalid("a token is not signed with RS256, ES256 or EdDSA"))
}

/// `crit` lists extensions that the reader must understand. This one understands none.
fn check_extensions(header: &Object) -> Result<(), Error> {
    if header.names("crit") {
        return Err(Error::invalid("a token has critical extensions"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use ring::rand::SystemRandom;
    use ring::signature::{Ed25519KeyPair, KeyPair as _};
    use serde_json::{Value, json};

    use super::*;
    use crate::keys::read_keys;

    struct Signer(Ed25519KeyPair);

    impl Signer {
        fn new() -> Self {
            let document = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
            Self(Ed25519KeyPair::from_pkcs8(document.as_ref()).unwrap())
        }

        fn jwk(&self, kid: &str) -> Value {
            let x = BASE64_URL_SAFE_NO_PAD.encode(self.0.public_key());
            json!({"kty": "OKP", "crv": "Ed25519", "kid": kid, "x": x})
        }

        fn sign(&self, header: &Value) -> String {
            let encode = |text: &str| BASE64_URL_SAFE_NO_PAD.encode(text);
            let signed = format!("{}.{}", encode(&header.to_string()), encode("{}"));
            let signature = BASE64_URL_SAFE_NO_PAD.encode(self.0.sign(signed.as_bytes()));
            format!("{signed}.{signature}")
        }
    }

    fn keys(all: &[Value]) -> Vec<Key> {
        read_keys(json!({ "keys": all }).to_string().as_bytes()).unwrap()
    }

    fn outcome(token: &str, keys: &[Key]) -> Result<(), NotSigned> {
        Unverified::parse(token).unwrap().verify(keys).map(drop)
    }

    #[test]
    fn a_token_is_verified_with_the_key_it_names() {
        let (a, b) = (Signer::new(), Signer::new());
        let both = keys(&[a.jwk("a"), b.jwk("b")]);
        let token = a.sign(&json!({"alg": "EdDSA", "kid": "a", "typ": "JWT"}));
        let verified = Unverified::parse(&token).unwrap().verify(&both).unwrap();
        assert_eq!(
            (verified.kind(), verified.payload()),
            (Some("JWT"), &b"{}"[..])
        );

        let wrong_name = a.sign(&json!({"alg": "EdDSA", "kid": "b"}));
        assert_eq!(outcome(&wrong_name, &both), Err(NotSigned::WrongSignature));
        let unknown = a.sign(&json!({"alg": "EdDSA", "kid": "c"}));
        assert_eq!(outcome(&unknown, &both), Err(NotSigned::UnknownKey));
        let other_type = a.sign(&json!({"alg": "ES256", "kid": "a"}));
        assert_eq!(outcome(&other_type, &both), Err(NotSigned::UnknownKey));
    }

    #[test]
    fn without_a_name_exactly_one_key_must_fit() {
        let (a, b) = (Signer::new(), Signer::new());
        let token = a.sign(&json!({"alg": "EdDSA"}));
        assert_eq!(outcome(&token, &keys(&[a.jwk("a")])), Ok(()));
        let both = keys(&[a.jwk("a"), b.jwk("b")]);
        assert_eq!(outcome(&token, &both), Err(NotSigned::UnknownKey));
        let same_name = keys(&[a.jwk("a"), b.jwk("a")]);
        let named = a.sign(&json!({"alg": "EdDSA", "kid": "a"}));
        assert_eq!(outcome(&named, &same_name), Err(NotSigned::UnknownKey));
    }

    #[test]
    fn unacceptable_headers_are_refused_before_any_key_is_looked_at() {
        let a = Signer::new();
        for header in [
            json!({}),
            json!({"alg": "none"}),
            json!({"alg": "HS256"}),
            json!({"alg": "RS512"}),
            json!({"alg": ["EdDSA"]}),
            json!({"alg": "EdDSA", "kid": 1}),
            json!({"alg": "EdDSA", "typ": 1}),
            json!({"alg": "EdDSA", "crit": ["b64"], "b64": false}),
            json!({"alg": "EdDSA", "crit": null}),
            json!("EdDSA"),
        ] {
            let token = a.sign(&header);
            assert!(Unverified::parse(&token).is_err(), "{header}");
        }
    }

    #[test]
    fn only_three_whole_parts_make_a_token() {
        let good = Signer::new().sign(&json!({"alg": "EdDSA"}));
        assert!(Unverified::parse(&good).is_ok());
        let two = good.rsplit_once('.').unwrap().0;
        for wrong in [
            String::new(),
            "..".to_owned(),
            two.to_owned(),
            format!("{good}.x"),
            format!("{good}.x.y"),
            format!("{good}="),
            format!("{good}{}", "A".repeat(MAX_TOKEN)),
        ] {
            assert!(Unverified::parse(&wrong).is_err());
        }
    }
}
