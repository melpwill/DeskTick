mod digest;
mod manifest;

pub use digest::{ParseDigestError, Sha256Digest};
pub use manifest::{
    ExeName, MANIFEST_NAME, MAX_EXE_BYTES, MAX_MANIFEST_BYTES, MAX_SIGNATURE_BYTES, ManifestError,
    SIGNATURE_NAME, UpdateManifest, parse_manifest, trusted_keys, verify_signature,
};

/// 更新ファイルの署名を確かめる、信頼するEd25519の公開鍵
pub const UPDATE_PUBLIC_KEYS: &[&str] =
    &["MCowBQYDK2VwAyEAlF6fH0+4P+Z7Y39/z1sOZUvoXbL3sXTG2Dwq5rLdXkc="];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 埋め込んだ鍵はすべてed25519_として読める() {
        assert_ne!(UPDATE_PUBLIC_KEYS.len(), 0);
        assert_eq!(
            trusted_keys(UPDATE_PUBLIC_KEYS).len(),
            UPDATE_PUBLIC_KEYS.len()
        );
    }
}
