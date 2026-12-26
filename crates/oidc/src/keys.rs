//! The provider's public keys: which of them count, and whether one made a signature.

use base64::Engine as _;
use base64::prelude::BASE64_URL_SAFE_NO_PAD;
use ring::signature;
use serde_json::Value;

use crate::Error;
use crate::object::Object;

/// A signature algorithm this client accepts. There is no `none` and no HMAC in here, so neither can
/// be chosen by anyone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Algorithm {
    Rs256,
    Es256,
    EdDsa,
}

impl Algorithm {
    const ALL: [Self; 3] = [Self::Rs256, Self::Es256, Self::EdDsa];

    fn name(self) -> &'static str {
        match self {
            Self::Rs256 => "RS256",
            Self::Es256 => "ES256",
            Self::EdDsa => "EdDSA",
        }
    }

    pub(crate) fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|one| one.name() == name)
    }
}

#[derive(Clone)]
enum Material {
    Rsa {
        n: Vec<u8>,
        e: Vec<u8>,
    },
    /// The uncompressed point.
    P256([u8; 65]),
    Ed25519([u8; 32]),
}

/// A public key of the provider, for signatures.
#[derive(Clone)]
pub(crate) struct Key {
    id: Option<String>,
    material: Material,
}

impl Key {
    pub(crate) fn id(&self) -> Option<&str> {
        self.id.as_deref()
    }

    /// The one algorithm of this key. Its type decides that, never a token.
    pub(crate) fn algorithm(&self) -> Algorithm {
        match self.material {
            Material::Rsa { .. } => Algorithm::Rs256,
            Material::P256(_) => Algorithm::Es256,
            Material::Ed25519(_) => Algorithm::EdDsa,
        }
    }

    pub(crate) fn signed(&self, message: &[u8], signature: &[u8]) -> bool {
        let outcome = match &self.material {
            Material::Rsa { n, e } => signature::RsaPublicKeyComponents { n, e }.verify(
                &signature::RSA_PKCS1_2048_8192_SHA256,
                message,
                signature,
            ),
            Material::P256(point) => {
                signature::UnparsedPublicKey::new(&signature::ECDSA_P256_SHA256_FIXED, point)
                    .verify(message, signature)
            }
            Material::Ed25519(point) => {
                signature::UnparsedPublicKey::new(&signature::ED25519, point)
                    .verify(message, signature)
            }
        };
        outcome.is_ok()
    }

    /// `None` for a key this client has no use for: another purpose, an unknown type, a weak one.
    fn read(jwk: &Object) -> Option<Self> {
        let material = material(jwk)?;
        let key = Self {
            id: jwk.optional_text("kid").ok()?.map(str::to_owned),
            material,
        };
        (is_for_signatures(jwk) && allows(jwk, key.algorithm())).then_some(key)
    }
}

fn material(jwk: &Object) -> Option<Material> {
    match (jwk.text("kty").ok()?, jwk.optional_text("crv").ok()?) {
        ("RSA", _) => {
            let n = number(jwk, "n").filter(|n| is_strong(n))?;
            Some(Material::Rsa {
                n,
                e: number(jwk, "e")?,
            })
        }
        ("EC", Some("P-256")) => {
            let (x, y): ([u8; 32], [u8; 32]) = (exactly(jwk, "x")?, exactly(jwk, "y")?);
            let mut point = [4; 65];
            point[1..33].copy_from_slice(&x);
            point[33..].copy_from_slice(&y);
            Some(Material::P256(point))
        }
        ("OKP", Some("Ed25519")) => exactly(jwk, "x").map(Material::Ed25519),
        _ => None,
    }
}

fn number(jwk: &Object, name: &str) -> Option<Vec<u8>> {
    BASE64_URL_SAFE_NO_PAD.decode(jwk.text(name).ok()?).ok()
}

fn exactly<const N: usize>(jwk: &Object, name: &str) -> Option<[u8; N]> {
    number(jwk, name)?.try_into().ok()
}

/// An RSA modulus of at least 2,048 bits, written without leading zeros.
fn is_strong(modulus: &[u8]) -> bool {
    match modulus.first() {
        None | Some(0) => false,
        Some(first) => modulus.len() > 256 || (modulus.len() == 256 && *first >= 0x80),
    }
}

/// `use` and `key_ops`, when they are there, must say that the key checks signatures.
fn is_for_signatures(jwk: &Object) -> bool {
    let usage = matches!(jwk.optional_text("use"), Ok(None | Some("sig")));
    let operations = match jwk.optional_texts("key_ops") {
        Ok(None) => true,
        Ok(Some(all)) => all.contains(&"verify"),
        Err(_) => false,
    };
    usage && operations
}

/// A key that names an algorithm is for that one only.
fn allows(jwk: &Object, algorithm: Algorithm) -> bool {
    match jwk.optional_text("alg") {
        Ok(None) => true,
        Ok(Some(name)) => name == algorithm.name(),
        Err(_) => false,
    }
}

/// Reads a key set. Keys that cannot be used are skipped, as the standard asks. A set without a
/// usable key is an error: authentik publishes an empty one while no signing key is chosen.
pub(crate) fn read_keys(body: &[u8]) -> Result<Vec<Key>, Error> {
    let set = Object::read("its key set", body)?;
    let listed = match set.get("keys") {
        None => &[],
        Some(Value::Array(keys)) => keys.as_slice(),
        Some(_) => return Err(set.unusable("keys")),
    };
    let keys: Vec<Key> = listed
        .iter()
        .filter_map(|key| Key::read(&Object::from_value("a key", key)?))
        .collect();
    if keys.is_empty() {
        return Err(Error::invalid(
            "it has no RS256, ES256 or EdDSA key: choose a signing key for this provider",
        ));
    }
    Ok(keys)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// The key of RFC 7515, A.2.
    const N: &str = "ofgWCuLjybRlzo0tZWJjNiuSfb4p4fAkd_wWJcyQoTbji9k0l8W26mPddxHmfHQp-Vaw-4qPCJrcS2mJPMEzP1Pt0Bm4d4QlL-yRT-SFd2lZS-pCgNMsD1W_YpRPEwOWvG6b32690r2jZ47soMZo9wGzjb_7OMg0LOL-bSf63kpaSHSXndS5z5rexMdbBYUsLA9e-KXBdQOS-UTo7WTBEMa2R2CapHg665xsmtdVMTBQY4uDZlxvb3qCo5ZwKh9kG4LT6_I5IhlJH7aGhyxXFvUK-DWNmoudF8NAco9_h9iaGNj8q2ethFkMLs91kzk2PAcDTW9gb54h4FRWyuXpoQ";
    /// Its message and signature.
    const SIGNED: &str = "eyJhbGciOiJSUzI1NiJ9.eyJpc3MiOiJqb2UiLA0KICJleHAiOjEzMDA4MTkzODAsDQogImh0dHA6Ly9leGFtcGxlLmNvbS9pc19yb290Ijp0cnVlfQ";
    const SIGNATURE: &str = "cC4hiUPoj9Eetdgtv3hF80EGrhuB__dzERat0XF9g2VtQgr9PJbu3XOiZj5RZmh7AAuHIm4Bh-0Qc_lF5YKt_O8W2Fp5jujGbds9uJdbF9CUAr7t1dnZcAcQjbKBYNX4BAynRFdiuB--f_nZLgrnbyTyWzO75vRK5h6xBArLIARNPvkSjtQBMHlb1L07Qe7K0GarZRmB_eSN9383LcOLn6_dO--xi12jzDwusC-eOkHWEsqtFZESc6BfI7noOPqvhJ1phCnvWh6IeYI2w9QOYEUipUTI8np6LbgGY9Fs98rqVt5AXLIhWkWywlVmtVrBp0igcN_IoypGlUPQGe77Rw";

    /// A real signature of `eyJhbGciOiJSUzI1NiJ9.e30` by a key of 1,024 bits, made with OpenSSL.
    const WEAK_N: &str = "6X_B7-YmYBZwBwDV1WkCouKVZ4OG0varp3I792uENNG_EEg75ssM_mK25wu8rgjceku71nAVS_ZEDiu-_gzMG0p6hUYftVrEwOLY_W6caBCN7QtoaZCPE0pusNhSQWNv-k2ExcvwVRu0x6Iylkiz0v12MbQcLRWKRiYMy4sN_RU";
    const WEAK_SIGNATURE: &str = "VOZ6LMyhlQiTHls_qU3wG7VsJLUt0iqLlvrHJdmfcsUi3RV8O_i4sQnFOPEdtipy7b8OCycJXPRNSmPkaT59FxX29rraZBC7dBK_UN5kQ6TG0hmIfujGA72SmSaKN3FmKjpDeh4I8z0_-WInVaXWnY9czrH-i9ASBUnwo4xtttM";

    fn decode(text: &str) -> Vec<u8> {
        BASE64_URL_SAFE_NO_PAD.decode(text).unwrap()
    }

    fn read_one(key: Value) -> Result<Key, Error> {
        let set = json!({ "keys": [key] }).to_string();
        read_keys(set.as_bytes()).map(|mut keys| keys.remove(0))
    }

    fn with(mut key: Value, name: &str, value: Value) -> Value {
        key[name] = value;
        key
    }

    #[test]
    fn rs256_agrees_with_the_published_example() {
        let key = read_one(json!({"kty": "RSA", "n": N, "e": "AQAB"})).unwrap();
        assert_eq!(key.algorithm(), Algorithm::Rs256);
        assert!(key.signed(SIGNED.as_bytes(), &decode(SIGNATURE)));
        assert!(!key.signed(&SIGNED.as_bytes()[1..], &decode(SIGNATURE)));
        assert!(!key.signed(SIGNED.as_bytes(), &decode(SIGNATURE)[1..]));
    }

    #[test]
    fn a_1024_bit_rsa_key_is_refused_twice() {
        assert!(read_one(json!({"kty": "RSA", "n": WEAK_N, "e": "AQAB"})).is_err());
        let key = Key {
            id: None,
            material: Material::Rsa {
                n: decode(WEAK_N),
                e: vec![1, 0, 1],
            },
        };
        assert!(!key.signed(b"eyJhbGciOiJSUzI1NiJ9.e30", &decode(WEAK_SIGNATURE)));
    }

    #[test]
    fn a_modulus_is_measured_in_bits() {
        let mut modulus = vec![0x80; 256];
        assert!(is_strong(&modulus));
        modulus[0] = 0x7f;
        assert!(!is_strong(&modulus), "2,047 bits");
        modulus.insert(0, 0);
        assert!(!is_strong(&modulus), "a zero in front adds nothing");
        assert!(!is_strong(&[]));
    }

    #[test]
    fn keys_for_other_purposes_are_skipped() {
        let rsa = json!({"kty": "RSA", "n": N, "e": "AQAB"});
        for (name, value) in [
            ("use", json!("sig")),
            ("key_ops", json!(["verify"])),
            ("alg", json!("RS256")),
            ("kid", json!("a")),
        ] {
            assert!(read_one(with(rsa.clone(), name, value)).is_ok(), "{name}");
        }
        for (name, value) in [
            ("use", json!("enc")),
            ("use", json!(1)),
            ("key_ops", json!(["encrypt"])),
            ("key_ops", json!("verify")),
            ("alg", json!("RS512")),
            ("alg", json!("HS256")),
            ("alg", json!(1)),
            ("kid", json!(1)),
            ("kty", json!("oct")),
            ("n", json!("%")),
            ("e", Value::Null),
        ] {
            assert!(
                read_one(with(rsa.clone(), name, value.clone())).is_err(),
                "{name}={value}"
            );
        }
    }

    #[test]
    fn points_of_the_wrong_size_or_curve_are_skipped() {
        let (short, right, long) = ("A".repeat(42), "A".repeat(43), "A".repeat(44));
        let ec = json!({"kty": "EC", "crv": "P-256", "x": right, "y": right});
        assert_eq!(read_one(ec.clone()).unwrap().algorithm(), Algorithm::Es256);
        assert!(read_one(with(ec.clone(), "crv", json!("P-384"))).is_err());
        // Together these two have the right length.
        let uneven = with(with(ec, "x", json!(&short[..42])), "y", json!(long));
        assert!(read_one(uneven).is_err());

        let ed = json!({"kty": "OKP", "crv": "Ed25519", "x": right});
        assert_eq!(read_one(ed.clone()).unwrap().algorithm(), Algorithm::EdDsa);
        assert!(read_one(with(ed.clone(), "crv", json!("X25519"))).is_err());
        assert!(read_one(with(ed, "x", json!(long))).is_err());
    }

    #[test]
    fn a_set_without_a_usable_key_says_what_to_do() {
        for set in ["{}", r#"{"keys": []}"#, r#"{"keys": [1, {"kty": "new"}]}"#] {
            let error = read_keys(set.as_bytes()).err().unwrap().to_string();
            assert!(error.contains("choose a signing key"), "{error}");
        }
        assert!(read_keys(br#"{"keys": {}}"#).is_err());
        assert!(read_keys(b"<html>").is_err());
    }

    #[test]
    fn only_three_algorithms_have_a_name() {
        for name in ["RS256", "ES256", "EdDSA"] {
            assert_eq!(Algorithm::named(name).map(Algorithm::name), Some(name));
        }
        for name in [
            "none", "None", "HS256", "RS384", "RS512", "PS256", "ES384", "ES256K", "eddsa", "",
        ] {
            assert_eq!(Algorithm::named(name), None, "{name}");
        }
    }
}
