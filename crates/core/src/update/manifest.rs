use std::fmt;

use base64::Engine;
use base64::engine::general_purpose::{GeneralPurpose, GeneralPurposeConfig};
use base64::engine::{DecodePaddingMode, general_purpose};
use ed25519_dalek::pkcs8::DecodePublicKey;
use ed25519_dalek::{Signature, VerifyingKey};
use serde::Deserialize;

use super::digest::Sha256Digest;
use crate::version::Version;

pub const MANIFEST_NAME: &str = "DeskTick-update.json";
pub const SIGNATURE_NAME: &str = "DeskTick-update.json.sig";
pub const MAX_MANIFEST_BYTES: usize = 4 * 1024;
pub const MAX_SIGNATURE_BYTES: usize = 1024;
pub const MAX_EXE_BYTES: u64 = 512 * 1024 * 1024;

const SIGNATURE_BASE64: GeneralPurpose = GeneralPurpose::new(
    &base64::alphabet::STANDARD,
    GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent),
);

/// 英数字・"_"・"."・"-"だけからなる".exe"のファイル名
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ExeName(String);

impl ExeName {
    fn parse(s: &str) -> Option<Self> {
        let stem = s.strip_suffix(".exe")?;
        let allowed = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-');
        (!stem.is_empty() && stem.chars().all(allowed)).then(|| Self(s.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ExeName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// 署名を確かめたリリースの内容の宣言
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateManifest {
    pub product: String,
    pub version: Version,
    pub file: ExeName,
    pub size: u64,
    pub sha256: Sha256Digest,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ManifestError {
    #[error("マニフェストをJSONとして読めません")]
    Json,
    #[error("別の製品のマニフェストです: {0}")]
    Product(String),
    #[error("マニフェストのバージョンが不正です: {0}")]
    Version(String),
    #[error("マニフェストのファイル名が不正です: {0}")]
    File(String),
    #[error("マニフェストのサイズが不正です: {0}")]
    Size(u64),
    #[error("マニフェストのSHA-256が不正です")]
    Sha256,
}

/// JSONのままのマニフェスト
#[derive(Deserialize)]
struct RawManifest {
    product: String,
    version: String,
    file: String,
    size: u64,
    sha256: String,
}

/// 署名を確かめたマニフェストを読む
///
/// # Errors
///
/// JSONとして読めない、別の製品のもの、項目の形式が不正なときにエラーを返す
pub fn parse_manifest(data: &[u8], product: &str) -> Result<UpdateManifest, ManifestError> {
    let raw: RawManifest = serde_json::from_slice(data).map_err(|_| ManifestError::Json)?;
    if raw.product != product {
        return Err(ManifestError::Product(raw.product));
    }
    // タグ名ではなくバージョンを書く決まりなので、"v"で始まるものは受け付けない
    let version = Some(&raw.version)
        .filter(|v| !v.starts_with('v'))
        .and_then(|v| v.parse::<Version>().ok())
        .ok_or_else(|| ManifestError::Version(raw.version.clone()))?;
    let file = ExeName::parse(&raw.file).ok_or_else(|| ManifestError::File(raw.file.clone()))?;
    if !(1..=MAX_EXE_BYTES).contains(&raw.size) {
        return Err(ManifestError::Size(raw.size));
    }
    let sha256 = raw.sha256.parse().map_err(|_| ManifestError::Sha256)?;
    Ok(UpdateManifest {
        product: raw.product,
        version,
        file,
        size: raw.size,
        sha256,
    })
}

/// 信頼する公開鍵のうち、Ed25519として読めるものだけを返す
#[must_use]
pub fn trusted_keys(spki_base64: &[&str]) -> Vec<VerifyingKey> {
    spki_base64
        .iter()
        .filter_map(|k| general_purpose::STANDARD.decode(k).ok())
        .filter_map(|der| VerifyingKey::from_public_key_der(&der).ok())
        .collect()
}

/// 署名ファイルを読む
fn parse_signature(signature_file: &[u8]) -> Option<Signature> {
    let text = std::str::from_utf8(signature_file).ok()?.trim();
    let bytes = SIGNATURE_BASE64.decode(text).ok()?;
    Signature::from_slice(&bytes).ok()
}

/// マニフェストの署名を、信頼する鍵のいずれかで確かめる
#[must_use]
pub fn verify_signature(data: &[u8], signature_file: &[u8], keys: &[VerifyingKey]) -> bool {
    parse_signature(signature_file)
        .is_some_and(|sig| keys.iter().any(|k| k.verify_strict(data, &sig).is_ok()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::Signer;
    use ed25519_dalek::SigningKey;
    use ed25519_dalek::pkcs8::EncodePublicKey;

    fn signing_key(seed: u8) -> SigningKey {
        SigningKey::from_bytes(&[seed; 32])
    }

    fn spki(key: &SigningKey) -> String {
        let der = key.verifying_key().to_public_key_der().unwrap();
        general_purpose::STANDARD.encode(der.as_bytes())
    }

    fn sign(key: &SigningKey, data: &[u8]) -> Vec<u8> {
        general_purpose::STANDARD
            .encode(key.sign(data).to_bytes())
            .into_bytes()
    }

    fn manifest_json(overrides: &serde_json::Value) -> Vec<u8> {
        let mut m = serde_json::json!({
            "product": "DeskTick",
            "version": "1.2.3",
            "file": "DeskTick.exe",
            "size": 1234,
            "sha256": Sha256Digest::of(b"exe").to_string(),
        });
        if let (Some(m), Some(o)) = (m.as_object_mut(), overrides.as_object()) {
            m.extend(o.clone());
        }
        serde_json::to_vec(&m).unwrap()
    }

    #[test]
    fn 署名ファイルの名前はマニフェストの名前に拡張子sigを付けたもの() {
        assert_eq!(SIGNATURE_NAME, format!("{MANIFEST_NAME}.sig"));
    }

    #[test]
    fn 信頼する鍵のいずれかで確かめられればtrue() {
        let (a, b) = (signing_key(1), signing_key(2));
        let keys = trusted_keys(&[&spki(&a), &spki(&b)]);
        let data = manifest_json(&serde_json::json!({}));
        assert!(verify_signature(&data, &sign(&b, &data), &keys));
        let padded_with_newline = [sign(&a, &data), b"\r\n".to_vec()].concat();
        assert!(verify_signature(&data, &padded_with_newline, &keys));
    }

    #[test]
    fn 改ざん_別の鍵の署名_壊れた署名はfalse() {
        let (a, other) = (signing_key(1), signing_key(3));
        let keys = trusted_keys(&[&spki(&a)]);
        let data = manifest_json(&serde_json::json!({}));
        let sig = sign(&a, &data);
        assert!(!verify_signature(b"tampered", &sig, &keys));
        assert!(!verify_signature(&data, &sign(&other, &data), &keys));
        assert!(!verify_signature(&data, b"not base64!", &keys));
        assert!(!verify_signature(&data, &sig[..40], &keys));
        assert!(!verify_signature(&data, &sig, &[]));
    }

    #[test]
    fn ed25519_でない鍵や壊れた鍵は使わない() {
        // P-256の公開鍵
        let p256 = "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEQd1uRpgVn6hjyQfM6YQJp/19Sx9EFp8b80VOWT2NrSTZh5Qn93oeOyWEzPQ+xX07+SXETFVSNV6yspVH3y4nBA==";
        assert_eq!(
            trusted_keys(&[p256, "broken", ""]),
            Vec::<VerifyingKey>::new()
        );
    }

    #[test]
    fn 正しいマニフェストを読む() {
        let m = parse_manifest(&manifest_json(&serde_json::json!({})), "DeskTick").unwrap();
        assert_eq!(m.version.to_string(), "1.2.3");
        assert_eq!(m.file.as_str(), "DeskTick.exe");
        assert_eq!(m.size, 1234);
        assert_eq!(m.sha256, Sha256Digest::of(b"exe"));
    }

    #[test]
    fn 不正な項目があれば読まない() {
        use serde_json::json;
        let cases = [
            json!({ "product": "Other" }),
            json!({ "version": "v1.2.3" }),
            json!({ "version": "1.2" }),
            json!({ "file": "../DeskTick.exe" }),
            json!({ "file": "DeskTick.zip" }),
            json!({ "file": ".exe" }),
            json!({ "size": 0 }),
            json!({ "size": MAX_EXE_BYTES + 1 }),
            json!({ "size": -1 }),
            json!({ "size": 1.5 }),
            json!({ "sha256": "ABC" }),
            json!({ "sha256": 1 }),
        ];
        for c in cases {
            assert!(
                parse_manifest(&manifest_json(&c), "DeskTick").is_err(),
                "{c}"
            );
        }
    }

    #[test]
    fn json_でない_オブジェクトでなければ読まない() {
        for data in [&b"{"[..], b"[]", b"null", b"\"x\""] {
            assert_eq!(parse_manifest(data, "DeskTick"), Err(ManifestError::Json));
        }
    }
}
