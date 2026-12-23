//! Verification of administrator-signed enterprise policies. The trust key is installed by IT.
use std::io::Read;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use base64::{
    Engine as _,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use ring::signature::{RSA_PSS_2048_8192_SHA256, UnparsedPublicKey};
use serde::Deserialize;

const INVALID: &str = "The enterprise signature is missing, invalid or expired.";

fn key_path() -> PathBuf {
    #[cfg(windows)]
    return PathBuf::from(r"C:\ProgramData\Ramal\enterprise-public-key");
    #[cfg(not(windows))]
    PathBuf::from("/etc/ramal/enterprise-public-key")
}

fn user_key_path() -> Option<PathBuf> {
    eframe::storage_dir("ramal").map(|dir| dir.join("enterprise-public-key"))
}

pub(crate) fn machine_key_present() -> bool {
    !matches!(std::fs::symlink_metadata(key_path()), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
}

pub(crate) fn required() -> bool {
    machine_key_present() || user_key_path().is_some_and(|p| {
        !matches!(std::fs::symlink_metadata(p), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
    })
}

fn trusted_key() -> Result<Option<Vec<u8>>, &'static str> {
    let machine = machine_key_present();
    let path = if machine {
        key_path()
    } else {
        user_key_path().ok_or(INVALID)?
    };
    let metadata = match std::fs::symlink_metadata(&path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(INVALID),
    };
    if !metadata.is_file() || metadata.len() > 2048 {
        return Err(INVALID);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let parent = path.parent().ok_or(INVALID)?;
        let dir = std::fs::symlink_metadata(parent).map_err(|_| INVALID)?;
        if machine
            && (metadata.uid() != 0
                || metadata.mode() & 0o022 != 0
                || !dir.is_dir()
                || dir.uid() != 0
                || dir.mode() & 0o022 != 0)
        {
            return Err(INVALID);
        }
    }
    let mut text = String::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(2049).read_to_string(&mut text))
        .map_err(|_| INVALID)?;
    let key = parse_public_key(&text)?;
    Ok(Some(key))
}

// Read a definite, minimally encoded DER value.
fn der_value<'a>(input: &mut &'a [u8], tag: u8) -> Result<&'a [u8], &'static str> {
    let (&actual, rest) = input.split_first().ok_or(INVALID)?;
    if actual != tag {
        return Err(INVALID);
    }
    let (&first, rest) = rest.split_first().ok_or(INVALID)?;
    let (len, rest) = if first < 128 {
        (usize::from(first), rest)
    } else {
        let count = usize::from(first & 0x7f);
        if count == 0 || count > 2 || rest.len() < count || rest[0] == 0 {
            return Err(INVALID);
        }
        let mut len = 0usize;
        for byte in &rest[..count] {
            len = (len << 8) | usize::from(*byte);
        }
        if len < 128 {
            return Err(INVALID);
        }
        (len, &rest[count..])
    };
    if rest.len() < len {
        return Err(INVALID);
    }
    let (value, rest) = rest.split_at(len);
    *input = rest;
    Ok(value)
}

fn der_wrap(tag: u8, value: &[u8]) -> Vec<u8> {
    let mut out = vec![tag];
    if value.len() < 128 {
        out.push(value.len() as u8);
    } else if value.len() < 256 {
        out.extend_from_slice(&[0x81, value.len() as u8]);
    } else {
        out.extend_from_slice(&[0x82, (value.len() >> 8) as u8, value.len() as u8]);
    }
    out.extend_from_slice(value);
    out
}

/// Validate an RSA SubjectPublicKeyInfo and return its PKCS#1 public key for ring.
fn rsa_public_key(der: &[u8]) -> Result<&[u8], &'static str> {
    let mut outer = der;
    let mut spki = der_value(&mut outer, 0x30)?;
    if !outer.is_empty() {
        return Err(INVALID);
    }
    let algorithm = der_value(&mut spki, 0x30)?;
    // rsaEncryption with NULL parameters. PSS parameters are fixed by PS256.
    if algorithm
        != [
            0x06, 0x09, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x01, 0x05, 0x00,
        ]
    {
        return Err(INVALID);
    }
    let bits = der_value(&mut spki, 0x03)?;
    let (&unused, pkcs1) = bits.split_first().ok_or(INVALID)?;
    if unused != 0 || !spki.is_empty() {
        return Err(INVALID);
    }
    let mut remaining = pkcs1;
    let mut integers = der_value(&mut remaining, 0x30)?;
    let modulus = der_value(&mut integers, 0x02)?;
    let exponent = der_value(&mut integers, 0x02)?;
    if !remaining.is_empty() || !integers.is_empty() || exponent.is_empty() || modulus.is_empty() {
        return Err(INVALID);
    }
    let modulus = if modulus[0] == 0 {
        if modulus.len() < 2 || modulus[1] & 0x80 == 0 {
            return Err(INVALID);
        }
        &modulus[1..]
    } else {
        if modulus[0] & 0x80 != 0 {
            return Err(INVALID);
        }
        modulus
    };
    let bit_len = modulus.len() * 8 - modulus[0].leading_zeros() as usize;
    if !(2048..=8192).contains(&bit_len) || exponent[0] & 0x80 != 0 {
        return Err(INVALID);
    }
    Ok(pkcs1)
}

/// Accept RSA public PEM in SPKI or PKCS#1 format, or base64url SPKI DER.
pub(crate) fn parse_public_key(text: &str) -> Result<Vec<u8>, &'static str> {
    let text = text.trim();
    if text.len() > 2048 {
        return Err(INVALID);
    }
    let key = if text.starts_with("-----BEGIN RSA PUBLIC KEY-----") {
        let body = text
            .strip_prefix("-----BEGIN RSA PUBLIC KEY-----")
            .and_then(|s| s.strip_suffix("-----END RSA PUBLIC KEY-----"))
            .ok_or(INVALID)?;
        let pkcs1 = STANDARD
            .decode(body.split_whitespace().collect::<String>())
            .map_err(|_| INVALID)?;
        let mut spki = vec![
            0x30, 0x0d, 0x06, 0x09, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x01, 0x05,
            0x00,
        ];
        let mut bits = vec![0];
        bits.extend_from_slice(&pkcs1);
        spki.extend_from_slice(&der_wrap(0x03, &bits));
        der_wrap(0x30, &spki)
    } else if text.starts_with("-----BEGIN PUBLIC KEY-----") {
        let body = text
            .strip_prefix("-----BEGIN PUBLIC KEY-----")
            .and_then(|s| s.strip_suffix("-----END PUBLIC KEY-----"))
            .ok_or(INVALID)?;
        STANDARD
            .decode(body.split_whitespace().collect::<String>())
            .map_err(|_| INVALID)?
    } else {
        URL_SAFE_NO_PAD.decode(text).map_err(|_| INVALID)?
    };
    rsa_public_key(&key)?;
    Ok(key)
}

pub(crate) fn fingerprint(key: &[u8]) -> String {
    use ring::digest::{SHA256, digest};
    digest(&SHA256, key)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(":")
}

pub(crate) fn verify_with_key(token: &str, key: &[u8]) -> Result<Vec<u8>, &'static str> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| INVALID)?
        .as_secs();
    verify_at(token.trim(), key, now)
}

pub(crate) fn key_matches_or_absent(key: &[u8]) -> Result<(), &'static str> {
    match trusted_key()? {
        Some(existing) if existing != key => Err("The public key differs from the trusted key."),
        _ => Ok(()),
    }
}

pub(crate) fn trusted_fingerprint() -> Result<Option<String>, &'static str> {
    Ok(trusted_key()?.map(|key| fingerprint(&key)))
}

pub(crate) fn save_user_key(key: &[u8]) -> Result<(), String> {
    if machine_key_present() || required() || crate::enterprise::machine_policy_present() {
        return Err("A trusted enterprise key is already installed.".into());
    }
    rsa_public_key(key)?;
    let path = user_key_path().ok_or(INVALID)?;
    std::fs::create_dir_all(path.parent().ok_or(INVALID)?).map_err(|e| e.to_string())?;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|e| e.to_string())?;
    use std::io::Write;
    file.write_all(URL_SAFE_NO_PAD.encode(key).as_bytes())
        .and_then(|_| file.sync_all())
        .map_err(|e| e.to_string())
}

pub(crate) fn remove_user_key() -> Result<(), String> {
    if machine_key_present() || crate::enterprise::machine_policy_present() {
        return Err("A machine enterprise policy is installed.".into());
    }
    let path = user_key_path().ok_or(INVALID)?;
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Header {
    alg: String,
    typ: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Claims {
    iss: String,
    aud: String,
    iat: u64,
    exp: u64,
    policy: serde_json::Value,
}

fn verify_at(token: &str, key: &[u8], now: u64) -> Result<Vec<u8>, &'static str> {
    let mut parts = token.split('.');
    let header = parts.next().ok_or(INVALID)?;
    let payload = parts.next().ok_or(INVALID)?;
    let signature = parts.next().ok_or(INVALID)?;
    if parts.next().is_some() {
        return Err(INVALID);
    }
    let decoded_header = URL_SAFE_NO_PAD.decode(header).map_err(|_| INVALID)?;
    let header_data: Header = serde_json::from_slice(&decoded_header).map_err(|_| INVALID)?;
    if header_data.alg != "PS256" || header_data.typ != "JWT" {
        return Err(INVALID);
    }
    let sig = URL_SAFE_NO_PAD.decode(signature).map_err(|_| INVALID)?;
    let signed = format!("{header}.{payload}");
    let pkcs1 = rsa_public_key(key)?;
    UnparsedPublicKey::new(&RSA_PSS_2048_8192_SHA256, pkcs1)
        .verify(signed.as_bytes(), &sig)
        .map_err(|_| INVALID)?;
    let decoded = URL_SAFE_NO_PAD.decode(payload).map_err(|_| INVALID)?;
    let claims: Claims = serde_json::from_slice(&decoded).map_err(|_| INVALID)?;
    if claims.iss != "ramal-enterprise"
        || claims.aud != "ramal"
        || claims.exp <= now
        || claims.exp <= claims.iat
        || claims.iat > now.saturating_add(60)
    {
        return Err(INVALID);
    }
    serde_json::to_vec(&claims.policy).map_err(|_| INVALID)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_key_formats_and_fingerprints() -> Result<(), Box<dyn std::error::Error>> {
        let encoded = include_str!("../tests/fixtures/enterprise-test-public-key").trim();
        let der = URL_SAFE_NO_PAD.decode(encoded)?;
        let pem = format!(
            "-----BEGIN PUBLIC KEY-----\n{}\n-----END PUBLIC KEY-----",
            STANDARD.encode(&der)
        );
        assert_eq!(parse_public_key(encoded)?, der);
        assert_eq!(parse_public_key(&pem)?, der);
        let pkcs1 = rsa_public_key(&der)?;
        let rsa_pem = format!(
            "-----BEGIN RSA PUBLIC KEY-----\n{}\n-----END RSA PUBLIC KEY-----",
            STANDARD.encode(pkcs1)
        );
        assert_eq!(parse_public_key(&rsa_pem)?, der);
        assert_eq!(fingerprint(&der).split(':').count(), 32);
        assert!(
            parse_public_key("-----BEGIN PRIVATE KEY-----\nAA==\n-----END PRIVATE KEY-----")
                .is_err()
        );
        assert!(parse_public_key("AA").is_err());
        assert!(parse_public_key(&URL_SAFE_NO_PAD.encode([7u8; 32])).is_err());
        Ok(())
    }

    fn verify_fixture(token: &str, key: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
        let payload = token.split('.').nth(1).ok_or("missing payload")?;
        let claims: Claims = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(payload)?)?;
        let policy = verify_at(token, key, claims.iat)
            .map_err(|e| -> Box<dyn std::error::Error> { e.into() })?;
        let policy: serde_json::Value = serde_json::from_slice(&policy)?;
        assert_eq!(policy["version"], 1);
        assert!(verify_at(token, key, claims.exp).is_err());
        assert!(verify_at(token, &[0; 32], claims.iat).is_err());
        assert!(verify_at(&format!("{token}x"), key, claims.iat).is_err());
        let modified = token.replace(payload, &URL_SAFE_NO_PAD.encode(b"{}"));
        assert!(verify_at(&modified, key, claims.iat).is_err());
        let wrong_alg = token.replacen(
            token.split('.').next().ok_or("header")?,
            &URL_SAFE_NO_PAD.encode(br#"{"alg":"RS256","typ":"JWT"}"#),
            1,
        );
        assert!(verify_at(&wrong_alg, key, claims.iat).is_err());
        Ok(())
    }

    #[test]
    fn verifies_openssl_signed_fixture() -> Result<(), Box<dyn std::error::Error>> {
        let token = include_str!("../tests/fixtures/enterprise-test-policy.jwt").trim();
        let key = parse_public_key(include_str!("../tests/fixtures/enterprise-test-public-key"))?;
        verify_fixture(token, &key)
    }

    #[test]
    fn verifies_browser_signed_rpol_fixture() -> Result<(), Box<dyn std::error::Error>> {
        let bundle: serde_json::Value = serde_json::from_str(include_str!(
            "../tests/fixtures/enterprise-html-policy.rpol"
        ))?;
        assert_eq!(bundle["format"], "ramal-policy");
        let key = parse_public_key(bundle["public_key"].as_str().ok_or("missing key")?)?;
        verify_fixture(bundle["jwt"].as_str().ok_or("missing JWT")?, &key)
    }
}
