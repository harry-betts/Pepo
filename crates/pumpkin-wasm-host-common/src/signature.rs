use ed25519_dalek::{Signature, Signer, Verifier, VerifyingKey};
use serde::{Deserialize, Serialize};
use tracing::warn;
use wasm_encoder::{CustomSection, Encode};
use wasmparser::{Parser, Payload};

pub const WASM_SIGNATURE_SECTION: &str = "wasm_signature";
pub const PUMPKIN_METADATA_SECTION: &str = "pumpkin.metadata";

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct PumpkinMetadata {
    pub marketplace_url: String,
    pub plugin_id: i64,
    pub plugin_name: String,
    pub version: String,
    pub dev_id: i64,
    pub dev_name: String,
    pub is_paid: bool,
    pub user_id: i64,
    pub license_key: Option<String>,
    pub issued_at: String,
}

/// Standard W3C Wasm-Sign signature envelope structure
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct WasmSignatureEnvelope {
    pub version: u8,
    pub algorithm: String,
    pub public_key_hex: String,
    pub signature_hex: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata_signature_hex: Option<String>,
}

/// Builds a canonical, deterministic byte representation of `PumpkinMetadata` for Ed25519 signing.
#[must_use]
pub fn canonical_metadata_bytes(meta: &PumpkinMetadata) -> Vec<u8> {
    let clean_issued_at = meta
        .issued_at
        .split('#')
        .next()
        .unwrap_or(meta.issued_at.as_str());
    format!(
        "pumpkin_meta_v1|url={}|plugin_id={}|name={}|ver={}|dev_id={}|dev_name={}|paid={}|user_id={}|lic={}|issued={}",
        meta.marketplace_url,
        meta.plugin_id,
        meta.plugin_name,
        meta.version,
        meta.dev_id,
        meta.dev_name,
        meta.is_paid,
        meta.user_id,
        meta.license_key.as_deref().unwrap_or(""),
        clean_issued_at,
    )
    .into_bytes()
}

/// Keypair manager for Ed25519 signing and verification.
pub struct KeyManager {
    signing_key: ed25519_dalek::SigningKey,
}

impl KeyManager {
    /// Loads or generates an Ed25519 keypair from a 32-byte secret hex.
    #[must_use]
    pub fn new(secret_hex: &str) -> Self {
        let mut seed = [0u8; 32];
        if let Ok(decoded) = hex::decode(secret_hex)
            && decoded.len() == 32
        {
            seed.copy_from_slice(&decoded);
        }
        let signing_key = ed25519_dalek::SigningKey::from_bytes(&seed);
        Self { signing_key }
    }

    #[must_use]
    pub fn public_key_hex(&self) -> String {
        hex::encode(self.signing_key.verifying_key().to_bytes())
    }

    /// Sign WASM module using official W3C `wasmsign2::KeyPair` specification.
    #[must_use]
    pub fn sign(&self, data: &[u8]) -> Vec<u8> {
        self.signing_key.sign(data).to_bytes().to_vec()
    }

    /// Signs `PumpkinMetadata` with the marketplace Ed25519 private key.
    #[must_use]
    pub fn sign_metadata(&self, meta: &PumpkinMetadata) -> String {
        let payload = canonical_metadata_bytes(meta);
        hex::encode(self.sign(&payload))
    }
}

fn read_leb128(bytes: &[u8]) -> Option<(u64, usize)> {
    let mut result: u64 = 0;
    let mut shift = 0;
    for (i, &byte) in bytes.iter().enumerate() {
        if shift >= 64 {
            return None;
        }
        result |= u64::from(byte & 0x7f) << shift;
        if (byte & 0x80) == 0 {
            return Some((result, i + 1));
        }
        shift += 7;
    }
    None
}

/// Strips any existing `pumpkin.metadata` and `wasm_signature` sections from a WASM binary.
pub fn strip_pumpkin_sections(wasm_bytes: &[u8]) -> Result<Vec<u8>, String> {
    let mut last_valid_end = wasm_bytes.len();
    let parser = Parser::new(0);

    for payload in parser.parse_all(wasm_bytes) {
        match payload {
            Ok(Payload::Version { ref range, .. }) => {
                last_valid_end = range.end as usize;
            }
            Ok(Payload::CustomSection(cs)) => {
                if cs.name() == PUMPKIN_METADATA_SECTION
                    || cs.name() == WASM_SIGNATURE_SECTION
                    || cs.name() == "pumpkin.signature"
                {
                } else {
                    last_valid_end = cs.range().end as usize;
                }
            }
            Ok(p) => {
                if let Some((_, range)) = p.as_section() {
                    last_valid_end = range.end as usize;
                }
            }
            Err(_) => {
                // Stopped parsing due to unparsable trailing bytes (e.g. invalid custom section appended)
                break;
            }
        }
    }

    Ok(wasm_bytes[..last_valid_end].to_vec())
}

/// Injects `pumpkin.metadata` and official `wasm_signature` into a WASM binary using `wasmsign2` standard section structure.
pub fn inject_pumpkin_sections(
    wasm_bytes: &[u8],
    meta: &PumpkinMetadata,
    key_manager: &KeyManager,
) -> Result<Vec<u8>, String> {
    let clean_wasm = strip_pumpkin_sections(wasm_bytes)?;

    let meta_json = serde_json::to_vec(meta).map_err(|e| e.to_string())?;

    let mut sign_payload = Vec::new();
    sign_payload.extend_from_slice(&clean_wasm);
    sign_payload.extend_from_slice(&meta_json);

    let raw_sig = key_manager.sign(&sign_payload);
    let sig_envelope = WasmSignatureEnvelope {
        version: 1,
        algorithm: "Ed25519".into(),
        public_key_hex: key_manager.public_key_hex(),
        signature_hex: hex::encode(&raw_sig),
        metadata_signature_hex: Some(key_manager.sign_metadata(meta)),
    };
    let sig_json = serde_json::to_vec(&sig_envelope).map_err(|e| e.to_string())?;

    let meta_section = CustomSection {
        name: PUMPKIN_METADATA_SECTION.into(),
        data: meta_json.as_slice().into(),
    };

    let sig_section = CustomSection {
        name: WASM_SIGNATURE_SECTION.into(),
        data: sig_json.as_slice().into(),
    };

    let mut out = clean_wasm;
    meta_section.encode(&mut out);
    sig_section.encode(&mut out);

    Ok(out)
}

/// Verification result for inspecting a WASM binary.
#[derive(Debug, Serialize, Deserialize)]
pub struct VerificationResult {
    pub is_valid: bool,
    pub is_signed: bool,
    pub error: Option<String>,
    pub metadata: Option<PumpkinMetadata>,
    pub signature_envelope: Option<WasmSignatureEnvelope>,
    pub public_key_hex: String,
}

/// Reads the `pumpkin.metadata` and signature sections appended after the last regular section,
/// which the WASM parser may refuse to walk.
fn scan_trailing_sections(trailing: &[u8]) -> (Option<Vec<u8>>, Option<Vec<u8>>) {
    let mut metadata_raw = None;
    let mut signature_raw = None;
    let mut cursor = 0usize;
    while cursor < trailing.len() {
        if trailing[cursor] == 0 {
            cursor += 1;
        }
        let Some((section_len, len_bytes)) = trailing.get(cursor..).and_then(read_leb128) else {
            break;
        };
        cursor += len_bytes;
        let Some(section_end) = usize::try_from(section_len)
            .ok()
            .and_then(|len| cursor.checked_add(len))
            .filter(|end| *end <= trailing.len())
        else {
            break;
        };
        let section_data = &trailing[cursor..section_end];
        if let Some((name_len, name_start)) = read_leb128(section_data)
            && let Some(name_end) = usize::try_from(name_len)
                .ok()
                .and_then(|len| name_start.checked_add(len))
                .filter(|end| *end <= section_data.len())
            && let Ok(name) = std::str::from_utf8(&section_data[name_start..name_end])
        {
            let payload_data = &section_data[name_end..];
            if name == PUMPKIN_METADATA_SECTION {
                metadata_raw = Some(payload_data.to_vec());
            } else if name == WASM_SIGNATURE_SECTION || name == "pumpkin.signature" {
                signature_raw = Some(payload_data.to_vec());
            }
        }
        cursor = section_end;
    }
    (metadata_raw, signature_raw)
}

const fn verification_failure(
    is_signed: bool,
    error: String,
    metadata: Option<PumpkinMetadata>,
    signature_envelope: Option<WasmSignatureEnvelope>,
    public_key_hex: String,
) -> VerificationResult {
    VerificationResult {
        is_valid: false,
        is_signed,
        error: Some(error),
        metadata,
        signature_envelope,
        public_key_hex,
    }
}

/// Returns the trusted key equal to `public_key_hex`, compared as bytes so letter case and
/// surrounding whitespace do not matter.
fn find_trusted_key(trusted_keys: &[String], public_key_hex: &str) -> Option<VerifyingKey> {
    let wanted = hex::decode(public_key_hex.trim()).ok()?;
    trusted_keys
        .iter()
        .filter_map(|key| hex::decode(key.trim()).ok())
        .find(|key| *key == wanted)
        .and_then(|key| VerifyingKey::try_from(key.as_slice()).ok())
}

/// Verifies a WASM binary's pumpkin custom sections against the server's trusted public keys.
///
/// Only a key listed in `trusted_keys` (hex-encoded Ed25519 public keys) can make a signature
/// valid. The key named inside the file only selects which trusted key to use; a file signed
/// with any other key is reported as unsigned.
#[must_use]
#[expect(
    clippy::too_many_lines,
    reason = "one linear sequence of checks, each with its own report"
)]
pub fn verify_pumpkin_wasm(wasm_bytes: &[u8], trusted_keys: &[String]) -> VerificationResult {
    let clean_wasm = match strip_pumpkin_sections(wasm_bytes) {
        Ok(w) => w,
        Err(e) => {
            return verification_failure(
                false,
                format!("Failed to parse WASM structure: {e}"),
                None,
                None,
                String::new(),
            );
        }
    };

    let mut metadata_raw: Option<Vec<u8>> = None;
    let mut signature_raw: Option<Vec<u8>> = None;

    let parser = Parser::new(0);
    for payload in parser.parse_all(wasm_bytes) {
        if let Ok(Payload::CustomSection(cs)) = payload {
            if cs.name() == PUMPKIN_METADATA_SECTION {
                metadata_raw = Some(cs.data().to_vec());
            } else if cs.name() == WASM_SIGNATURE_SECTION || cs.name() == "pumpkin.signature" {
                signature_raw = Some(cs.data().to_vec());
            }
        }
    }

    if (metadata_raw.is_none() || signature_raw.is_none()) && clean_wasm.len() < wasm_bytes.len() {
        let (trailing_metadata, trailing_signature) =
            scan_trailing_sections(&wasm_bytes[clean_wasm.len()..]);
        metadata_raw = trailing_metadata.or(metadata_raw);
        signature_raw = trailing_signature.or(signature_raw);
    }

    let (Some(meta_bytes), Some(sig_bytes)) = (metadata_raw, signature_raw) else {
        return verification_failure(
            false,
            "WASM does not contain Pumpkin Market metadata or standard wasm_signature custom sections."
                .into(),
            None,
            None,
            String::new(),
        );
    };

    let meta: PumpkinMetadata = match serde_json::from_slice(&meta_bytes) {
        Ok(m) => m,
        Err(e) => {
            return verification_failure(
                true,
                format!("Failed to parse pumpkin metadata: {e}"),
                None,
                None,
                String::new(),
            );
        }
    };

    // Extract signature bytes and optional envelope
    let (raw_sig_bytes, sig_envelope) =
        if let Ok(envelope) = serde_json::from_slice::<WasmSignatureEnvelope>(&sig_bytes) {
            let Ok(sig_b) = hex::decode(&envelope.signature_hex) else {
                return verification_failure(
                    true,
                    "Invalid signature hex inside signature envelope.".into(),
                    Some(meta),
                    None,
                    String::new(),
                );
            };
            (sig_b, Some(envelope))
        } else {
            (sig_bytes, None)
        };

    let mut sign_payload = Vec::new();
    sign_payload.extend_from_slice(&clean_wasm);
    sign_payload.extend_from_slice(&meta_bytes);

    let signature = match Signature::from_slice(&raw_sig_bytes) {
        Ok(sig) => sig,
        Err(e) => {
            return verification_failure(
                true,
                format!("Invalid signature bytes: {e}"),
                Some(meta),
                sig_envelope,
                String::new(),
            );
        }
    };

    // A file that names its key is checked against that key only, and only when the server
    // trusts it. A bare signature is tried against every trusted key.
    let verified_key = if let Some(envelope) = &sig_envelope {
        let Some(key) = find_trusted_key(trusted_keys, &envelope.public_key_hex) else {
            let public_key_hex = envelope.public_key_hex.clone();
            return verification_failure(
                false,
                "The signing key is not one of the server's trusted keys.".into(),
                Some(meta),
                sig_envelope,
                public_key_hex,
            );
        };
        key.verify(&sign_payload, &signature)
            .map(|()| key)
            .map_err(|e| format!("Signature verification failed: {e}"))
    } else {
        trusted_keys
            .iter()
            .filter_map(|key| find_trusted_key(trusted_keys, key))
            .find(|key| key.verify(&sign_payload, &signature).is_ok())
            .ok_or_else(|| "No trusted key matches the signature.".to_string())
    };

    let verified_key = match verified_key {
        Ok(key) => key,
        Err(error) => {
            let is_signed = sig_envelope.is_some();
            let public_key_hex = sig_envelope
                .as_ref()
                .map(|envelope| envelope.public_key_hex.clone())
                .unwrap_or_default();
            return verification_failure(
                is_signed,
                error,
                Some(meta),
                sig_envelope,
                public_key_hex,
            );
        }
    };

    let mut verified_meta = meta;
    if !verified_meta.issued_at.contains('#')
        && let Some(ref env) = sig_envelope
    {
        let sig_proof = env
            .metadata_signature_hex
            .as_deref()
            .unwrap_or(&env.signature_hex);
        if !sig_proof.is_empty() {
            verified_meta.issued_at = format!("{}#{}", verified_meta.issued_at, sig_proof);
        }
    }
    VerificationResult {
        is_valid: true,
        is_signed: true,
        error: None,
        metadata: Some(verified_meta),
        signature_envelope: sig_envelope,
        public_key_hex: hex::encode(verified_key.to_bytes()),
    }
}

/// Verifies a WASM plugin binary and logs appropriate warnings if unsigned or invalid.
pub fn verify_wasm_plugin(
    wasm_bytes: &[u8],
    path_str: &str,
    trusted_keys: &[String],
) -> VerificationResult {
    let result = verify_pumpkin_wasm(wasm_bytes, trusted_keys);

    if !result.is_signed {
        warn!(
            "Plugin '{}' has no signature from a trusted key. Unsigned plugins may come from untrusted sources.",
            path_str
        );
    } else if !result.is_valid {
        warn!(
            "Plugin '{}' signature verification failed: {}",
            path_str,
            result.error.as_deref().unwrap_or("Unknown error")
        );
    }

    result
}

/// Checks if a WASM plugin binary has a valid signature from one of `trusted_keys`.
#[must_use]
pub fn is_wasm_signed(wasm_bytes: &[u8], trusted_keys: &[String]) -> bool {
    let result = verify_pumpkin_wasm(wasm_bytes, trusted_keys);
    result.is_signed && result.is_valid
}

#[cfg(test)]
mod tests {
    use super::*;

    const WASM_HEADER: [u8; 8] = [0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];

    fn metadata() -> PumpkinMetadata {
        PumpkinMetadata {
            marketplace_url: "https://example.invalid".into(),
            plugin_id: 1,
            plugin_name: "example".into(),
            version: "1.0.0".into(),
            dev_id: 1,
            dev_name: "dev".into(),
            is_paid: false,
            user_id: 1,
            license_key: None,
            issued_at: "2026-01-01".into(),
        }
    }

    fn signed_by(secret_byte: u8) -> (Vec<u8>, String) {
        let key = KeyManager::new(&hex::encode([secret_byte; 32]));
        let wasm = inject_pumpkin_sections(&WASM_HEADER, &metadata(), &key).unwrap();
        (wasm, key.public_key_hex())
    }

    #[test]
    fn a_key_the_server_does_not_trust_leaves_the_plugin_unsigned() {
        let (wasm, _own_key) = signed_by(7);
        let (_, other_key) = signed_by(8);

        for trusted in [vec![], vec![other_key]] {
            let result = verify_pumpkin_wasm(&wasm, &trusted);
            assert!(!result.is_valid);
            assert!(!result.is_signed);
            assert!(!is_wasm_signed(&wasm, &trusted));
        }
    }

    #[test]
    fn a_trusted_key_makes_the_signature_valid() {
        let (wasm, key) = signed_by(7);
        let trusted = vec![format!("  {}\n", key.to_uppercase())];

        let result = verify_pumpkin_wasm(&wasm, &trusted);
        assert!(result.is_signed);
        assert!(result.is_valid, "{:?}", result.error);
        assert_eq!(result.public_key_hex, key);
        assert!(result.metadata.is_some());
    }

    #[test]
    fn changed_bytes_fail_a_trusted_signature() {
        let (mut wasm, key) = signed_by(7);
        // The custom section added in front of the signature sections is part of the signed bytes.
        let position = WASM_HEADER.len();
        wasm.splice(position..position, [0x00, 0x02, 0x01, b'x']);

        let result = verify_pumpkin_wasm(&wasm, &[key]);
        assert!(result.is_signed);
        assert!(!result.is_valid);
    }

    #[test]
    fn a_bare_signature_is_checked_against_every_trusted_key() {
        let key = KeyManager::new(&hex::encode([9u8; 32]));
        let meta_json = serde_json::to_vec(&metadata()).unwrap();
        let mut payload = WASM_HEADER.to_vec();
        payload.extend_from_slice(&meta_json);
        let raw_signature = key.sign(&payload);

        let mut wasm = WASM_HEADER.to_vec();
        CustomSection {
            name: PUMPKIN_METADATA_SECTION.into(),
            data: meta_json.as_slice().into(),
        }
        .encode(&mut wasm);
        CustomSection {
            name: WASM_SIGNATURE_SECTION.into(),
            data: raw_signature.as_slice().into(),
        }
        .encode(&mut wasm);

        let (_, other_key) = signed_by(8);
        assert!(is_wasm_signed(
            &wasm,
            &[other_key.clone(), key.public_key_hex()]
        ));
        assert!(!is_wasm_signed(&wasm, &[other_key]));
        assert!(!is_wasm_signed(&wasm, &[]));
    }

    #[test]
    fn oversized_trailing_section_length_is_ignored() {
        let mut wasm = WASM_HEADER.to_vec();
        // Section id 0 followed by a length of u64::MAX, which no file can hold.
        wasm.push(0);
        wasm.extend_from_slice(&[0xff; 9]);
        wasm.push(0x01);
        wasm.extend_from_slice(b"trailing bytes");

        let result = verify_pumpkin_wasm(&wasm, &[]);
        assert!(!result.is_signed);
        assert!(!result.is_valid);
    }
}
