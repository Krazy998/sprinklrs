use aws_lc_rs::signature::{UnparsedPublicKey, ED25519};
use sha2::{Digest, Sha256};

#[derive(Debug, thiserror::Error)]
pub enum VerifyError {
    #[error("invalid hex encoding: {0}")]
    InvalidHex(#[from] hex::FromHexError),
    #[error("invalid public key length (expected 32 bytes)")]
    InvalidPublicKeyLength,
    #[error("invalid signature length (expected 64 bytes)")]
    InvalidSignatureLength,
    #[error("invalid ed25519 key or signature: {0}")]
    Ed25519(String),
    #[error("sha256 mismatch: expected {expected}, got {actual}")]
    Sha256Mismatch { expected: String, actual: String },
}

/// Computes lowercase hex-encoded SHA-256 digest of `bytes`.
pub fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

/// Verifies both the SHA-256 checksum and Ed25519 signature of a downloaded release artifact.
pub fn verify_artifact(
    payload: &[u8],
    expected_sha256_hex: &str,
    signature_hex: &str,
    public_key_hex: &str,
) -> Result<(), VerifyError> {
    let actual_sha = sha256_hex(payload);
    if !actual_sha.eq_ignore_ascii_case(expected_sha256_hex.trim()) {
        return Err(VerifyError::Sha256Mismatch {
            expected: expected_sha256_hex.to_string(),
            actual: actual_sha,
        });
    }

    let pk_bytes = hex::decode(public_key_hex.trim())?;
    let pk_arr: [u8; 32] = pk_bytes
        .try_into()
        .map_err(|_| VerifyError::InvalidPublicKeyLength)?;

    let sig_bytes = hex::decode(signature_hex.trim())?;
    let sig_arr: [u8; 64] = sig_bytes
        .try_into()
        .map_err(|_| VerifyError::InvalidSignatureLength)?;

    let verifying_key = UnparsedPublicKey::new(&ED25519, pk_arr);
    verifying_key
        .verify(payload, &sig_arr)
        .map_err(|_| VerifyError::Ed25519("signature verification failed".to_string()))?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair};

    use super::*;
    use crate::RELEASE_PUBLIC_KEY_HEX;

    #[test]
    fn baked_in_public_key_is_valid_ed25519() {
        let bytes = hex::decode(RELEASE_PUBLIC_KEY_HEX).expect("valid hex");
        let arr: [u8; 32] = bytes.try_into().expect("32-byte Ed25519 public key");
        assert!(
            arr.iter().any(|&b| b != 0),
            "public key must not be all-zero"
        );
        let verifier = UnparsedPublicKey::new(&ED25519, arr);
        assert!(verifier.verify(b"test", &[0u8; 64]).is_err());
    }

    #[test]
    fn verifies_valid_signature_and_rejects_tampering() {
        let seed = [42u8; 32];
        let key_pair = Ed25519KeyPair::from_seed_unchecked(&seed).expect("valid Ed25519 seed");
        let pub_hex = hex::encode(key_pair.public_key().as_ref());

        let payload = b"sprinklrs-arm64-release-binary";
        let sha = sha256_hex(payload);
        let sig_hex = hex::encode(key_pair.sign(payload).as_ref());

        verify_artifact(payload, &sha, &sig_hex, &pub_hex).expect("valid artifact must verify");

        // Tampered payload fails SHA-256
        let tampered = b"sprinklrs-arm64-tampered-binary";
        assert!(matches!(
            verify_artifact(tampered, &sha, &sig_hex, &pub_hex),
            Err(VerifyError::Sha256Mismatch { .. })
        ));

        // Tampered payload with updated SHA still fails Ed25519
        let tampered_sha = sha256_hex(tampered);
        assert!(matches!(
            verify_artifact(tampered, &tampered_sha, &sig_hex, &pub_hex),
            Err(VerifyError::Ed25519(_))
        ));
    }
}
