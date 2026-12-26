use anyhow::{Result, anyhow};
use base64::Engine as _;
use base64::prelude::BASE64_URL_SAFE_NO_PAD;
use ring::rand::{SecureRandom as _, SystemRandom};
use ring::signature::{
    ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, Ed25519KeyPair, KeyPair as _, RSA_PKCS1_SHA256,
};
use ring::{error, hmac, rsa};
use serde_json::{Map, Value, json};

use crate::Misbehaviour;
use crate::rsa::{E, N, published_key};

/// The kind of key that signs tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignWith {
    Ed25519,
    P256,
    /// RS256, as authentik does unless told otherwise. ring cannot make such a key, so it is always
    /// the published one of RFC 7515, and [`KeyName::Same`] changes nothing about it.
    Rsa,
}

impl SignWith {
    pub const ALL: [Self; 3] = [Self::Ed25519, Self::P256, Self::Rsa];
}

/// What the new keys are called.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyName {
    /// Like nothing before.
    New,
    /// Like the ones they replace.
    Same,
}

struct Keys {
    ed: Ed25519KeyPair,
    ec: EcdsaKeyPair,
    rsa: rsa::KeyPair,
}

pub(crate) struct Signer {
    pub(crate) kind: SignWith,
    name: String,
    keys: Keys,
}

fn broken(what: &'static str) -> impl FnOnce(error::Unspecified) -> anyhow::Error {
    move |_: error::Unspecified| anyhow!("ring failed: {what}")
}

/// 256 random bits as text.
pub(crate) fn random_text() -> Result<String> {
    let mut bytes = [0; 32];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(broken("randomness"))?;
    Ok(BASE64_URL_SAFE_NO_PAD.encode(bytes))
}

fn encode(value: &Value) -> String {
    BASE64_URL_SAFE_NO_PAD.encode(value.to_string())
}

impl Keys {
    fn new() -> Result<Self> {
        let rng = SystemRandom::new();
        let rejected = |error: error::KeyRejected| anyhow!("ring rejected its own key: {error}");
        let ed = Ed25519KeyPair::generate_pkcs8(&rng).map_err(broken("Ed25519"))?;
        let kind = &ECDSA_P256_SHA256_FIXED_SIGNING;
        let ec = EcdsaKeyPair::generate_pkcs8(kind, &rng).map_err(broken("P-256"))?;
        Ok(Self {
            ed: Ed25519KeyPair::from_pkcs8(ed.as_ref()).map_err(rejected)?,
            ec: EcdsaKeyPair::from_pkcs8(kind, ec.as_ref(), &rng).map_err(rejected)?,
            rsa: published_key()?,
        })
    }

    fn sign(&self, kind: SignWith, message: &[u8]) -> Result<Vec<u8>> {
        match kind {
            SignWith::Ed25519 => Ok(self.ed.sign(message).as_ref().to_vec()),
            SignWith::P256 => {
                let signature = self.ec.sign(&SystemRandom::new(), message);
                Ok(signature.map_err(broken("signing"))?.as_ref().to_vec())
            }
            SignWith::Rsa => {
                let mut signature = vec![0; self.rsa.public().modulus_len()];
                self.rsa
                    .sign(
                        &RSA_PKCS1_SHA256,
                        &SystemRandom::new(),
                        message,
                        &mut signature,
                    )
                    .map_err(broken("signing"))?;
                Ok(signature)
            }
        }
    }

    fn public(&self, kind: SignWith) -> &[u8] {
        match kind {
            SignWith::Ed25519 => self.ed.public_key().as_ref(),
            SignWith::P256 => self.ec.public_key().as_ref(),
            SignWith::Rsa => self.rsa.public_key().as_ref(),
        }
    }
}

impl Signer {
    pub(crate) fn new() -> Result<Self> {
        Ok(Self {
            kind: SignWith::Ed25519,
            name: random_text()?,
            keys: Keys::new()?,
        })
    }

    pub(crate) fn replace(&mut self, name: KeyName) -> Result<()> {
        if name == KeyName::New {
            self.name = random_text()?;
        }
        self.keys = Keys::new()?;
        Ok(())
    }

    fn key_id(&self) -> String {
        match self.kind {
            SignWith::Ed25519 => format!("ed-{}", self.name),
            SignWith::P256 => format!("ec-{}", self.name),
            SignWith::Rsa => format!("rsa-{}", self.name),
        }
    }

    /// All signing keys, between two that a client must skip.
    pub(crate) fn key_set(&self) -> Value {
        let encode = |bytes: &[u8]| BASE64_URL_SAFE_NO_PAD.encode(bytes);
        let (ed, ec) = (
            self.keys.public(SignWith::Ed25519),
            self.keys.public(SignWith::P256),
        );
        let (x, y) = ec.get(1..).unwrap_or_default().split_at(32);
        json!({ "keys": [
            {"kid": "lattice", "kty": "AKP", "alg": "ML-DSA-65", "pub": "AAAA"},
            {"kid": format!("ed-{}", self.name), "kty": "OKP", "crv": "Ed25519", "alg": "EdDSA",
             "use": "sig", "x": encode(ed)},
            {"kid": format!("ec-{}", self.name), "kty": "EC", "crv": "P-256", "alg": "ES256",
             "use": "sig", "x": encode(x), "y": encode(y)},
            {"kid": format!("rsa-{}", self.name), "kty": "RSA", "alg": "RS256", "use": "sig",
             "n": N, "e": E},
            {"kid": "encryption", "kty": "EC", "crv": "P-256", "use": "enc",
             "x": encode(x), "y": encode(y)},
        ]})
    }

    /// Signs a token, or does it as wrongly as asked.
    pub(crate) fn sign(
        &self,
        typ: &str,
        mut claims: Map<String, Value>,
        (rules, client_secret): (&[Misbehaviour], &str),
    ) -> Result<String> {
        let mut header = json!({"alg": self.algorithm(), "kid": self.key_id(), "typ": typ});
        for rule in rules {
            change_header(rule, &mut header);
            change_claims(rule, &mut claims);
        }
        let mut claims = Value::Object(claims);
        let signed = format!("{}.{}", encode(&header), encode(&claims));
        let mut signature = self.keys.sign(self.kind, signed.as_bytes())?;
        for rule in rules {
            if let Some(wrong) = self.wrong_signature(rule, signed.as_bytes(), client_secret)? {
                signature = wrong;
            }
        }
        if rules.contains(&Misbehaviour::ChangedPayload) {
            claims["sub"] = json!("somebody-else");
        }
        let signature = BASE64_URL_SAFE_NO_PAD.encode(signature);
        let token = format!("{}.{}.{signature}", encode(&header), encode(&claims));
        if rules.contains(&Misbehaviour::Encrypted) {
            return Ok(format!("{token}.{signature}.{signature}"));
        }
        Ok(token)
    }

    fn algorithm(&self) -> &'static str {
        match self.kind {
            SignWith::Ed25519 => "EdDSA",
            SignWith::P256 => "ES256",
            SignWith::Rsa => "RS256",
        }
    }

    fn wrong_signature(
        &self,
        rule: &Misbehaviour,
        message: &[u8],
        client_secret: &str,
    ) -> Result<Option<Vec<u8>>> {
        let hmac = |key: &[u8]| {
            let key = hmac::Key::new(hmac::HMAC_SHA256, key);
            hmac::sign(&key, message).as_ref().to_vec()
        };
        if *rule == Misbehaviour::NoneAlgorithm {
            return Ok(Some(Vec::new()));
        }
        if *rule == Misbehaviour::SignedWithClientSecret {
            return Ok(Some(hmac(client_secret.as_bytes())));
        }
        if *rule == Misbehaviour::SignedWithPublicKey {
            return Ok(Some(hmac(self.keys.public(self.kind))));
        }
        if *rule == Misbehaviour::ForeignKey {
            // There is no second RSA key. A signature of something else is as wrong.
            let message = if self.kind == SignWith::Rsa {
                b""
            } else {
                message
            };
            return Keys::new()?.sign(self.kind, message).map(Some);
        }
        Ok(None)
    }
}

fn change_header(rule: &Misbehaviour, header: &mut Value) {
    if let Misbehaviour::Header(name, value) = rule {
        header[name] = value.clone();
        if value.is_null()
            && let Some(fields) = header.as_object_mut()
        {
            fields.remove(*name);
        }
    }
    if *rule == Misbehaviour::NoneAlgorithm {
        header["alg"] = json!("none");
    }
    let hmac = [
        Misbehaviour::SignedWithClientSecret,
        Misbehaviour::SignedWithPublicKey,
    ];
    if hmac.contains(rule) {
        header["alg"] = json!("HS256");
    }
}

fn change_claims(rule: &Misbehaviour, claims: &mut Map<String, Value>) {
    if let Misbehaviour::Claim(name, value) = rule {
        claims.insert((*name).to_owned(), value.clone());
    }
    if let Misbehaviour::NoClaim(name) = rule {
        claims.remove(*name);
    }
    if *rule == Misbehaviour::WrongNonce && claims.contains_key("nonce") {
        claims.insert("nonce".to_owned(), json!("the-nonce-of-somebody-else"));
    }
}
