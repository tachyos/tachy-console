//! Control-plane artifact verification for model deployment.
//!
//! This module verifies immutable metadata before a plan can reference a
//! model. It does not download arbitrary URLs, expose a cache path, or enter a
//! Warp execution hot path.

pub mod transfer;

use sha2::{Digest, Sha256};
use std::collections::HashSet;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtifactManifest {
    pub artifact_id: String,
    pub source_ref: String,
    pub digest: String,
    pub signature_ref: String,
    pub sbom_ref: String,
    pub license_ref: String,
    pub tenant_scope: String,
    pub revoked: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtifactPolicy {
    pub allowed_source_prefixes: Vec<String>,
    pub trusted_signature_prefixes: Vec<String>,
    pub revoked_digests: HashSet<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArtifactError {
    EmptyField(&'static str),
    SourceNotAllowed,
    SignatureNotTrusted,
    DigestMismatch { expected: String, actual: String },
    Revoked,
    TenantMismatch,
}

impl std::fmt::Display for ArtifactError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::EmptyField(field) => write!(f, "artifact field is empty: {field}"),
            Self::SourceNotAllowed => f.write_str("artifact source is not allowlisted"),
            Self::SignatureNotTrusted => f.write_str("artifact signature is not trusted"),
            Self::DigestMismatch { expected, actual } => {
                write!(
                    f,
                    "artifact digest mismatch: expected {expected}, got {actual}"
                )
            }
            Self::Revoked => f.write_str("artifact is revoked"),
            Self::TenantMismatch => f.write_str("artifact tenant scope does not match"),
        }
    }
}

impl std::error::Error for ArtifactError {}

impl ArtifactManifest {
    pub fn verify_bytes(
        &self,
        content: &[u8],
        tenant_scope: &str,
        policy: &ArtifactPolicy,
    ) -> Result<(), ArtifactError> {
        for (name, value) in [
            ("artifact_id", &self.artifact_id),
            ("source_ref", &self.source_ref),
            ("digest", &self.digest),
            ("signature_ref", &self.signature_ref),
            ("sbom_ref", &self.sbom_ref),
            ("license_ref", &self.license_ref),
            ("tenant_scope", &self.tenant_scope),
        ] {
            if value.is_empty() {
                return Err(ArtifactError::EmptyField(name));
            }
        }
        if self.tenant_scope != tenant_scope {
            return Err(ArtifactError::TenantMismatch);
        }
        if self.revoked || policy.revoked_digests.contains(&self.digest) {
            return Err(ArtifactError::Revoked);
        }
        if !policy
            .allowed_source_prefixes
            .iter()
            .any(|prefix| self.source_ref.starts_with(prefix))
        {
            return Err(ArtifactError::SourceNotAllowed);
        }
        if !policy
            .trusted_signature_prefixes
            .iter()
            .any(|prefix| self.signature_ref.starts_with(prefix))
        {
            return Err(ArtifactError::SignatureNotTrusted);
        }
        let actual = format!("sha256:{:x}", Sha256::digest(content));
        if actual != self.digest {
            return Err(ArtifactError::DigestMismatch {
                expected: self.digest.clone(),
                actual,
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(content: &[u8]) -> ArtifactManifest {
        ArtifactManifest {
            artifact_id: "model-small".into(),
            source_ref: "catalog://approved/model-small".into(),
            digest: format!("sha256:{:x}", Sha256::digest(content)),
            signature_ref: "sigstore://trusted/model-small".into(),
            sbom_ref: "sbom:model-small:v1".into(),
            license_ref: "license:apache-2.0".into(),
            tenant_scope: "tenant-a".into(),
            revoked: false,
        }
    }

    fn policy() -> ArtifactPolicy {
        ArtifactPolicy {
            allowed_source_prefixes: vec!["catalog://approved/".into()],
            trusted_signature_prefixes: vec!["sigstore://trusted/".into()],
            revoked_digests: HashSet::new(),
        }
    }

    #[test]
    fn artifact_verification_requires_digest_source_signature_and_tenant() {
        let content = b"model bytes used only for the control-plane test";
        manifest(content)
            .verify_bytes(content, "tenant-a", &policy())
            .unwrap();
        assert!(matches!(
            manifest(b"other").verify_bytes(content, "tenant-a", &policy()),
            Err(ArtifactError::DigestMismatch { .. })
        ));
        assert_eq!(
            manifest(content).verify_bytes(content, "tenant-b", &policy()),
            Err(ArtifactError::TenantMismatch)
        );
    }

    #[test]
    fn revoked_or_untrusted_artifacts_are_rejected_before_planning() {
        let content = b"model";
        let mut revoked = manifest(content);
        revoked.revoked = true;
        assert_eq!(
            revoked.verify_bytes(content, "tenant-a", &policy()),
            Err(ArtifactError::Revoked)
        );
        let mut unsigned = manifest(content);
        unsigned.signature_ref = "unknown:model".into();
        assert_eq!(
            unsigned.verify_bytes(content, "tenant-a", &policy()),
            Err(ArtifactError::SignatureNotTrusted)
        );
    }

    #[test]
    fn source_allowlist_rejects_arbitrary_download_reference() {
        let content = b"model";
        let mut external = manifest(content);
        external.source_ref = "https://example.invalid/model".into();
        assert_eq!(
            external.verify_bytes(content, "tenant-a", &policy()),
            Err(ArtifactError::SourceNotAllowed)
        );
    }
}
