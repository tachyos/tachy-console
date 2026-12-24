//! A signed, immutable transfer. An admitted range only belongs in quarantine.
//! Use a fresh policy read on resume, verification, publication and consumption.
//! The caller serializes admission with its local grant and storage transaction.
use sha2::{Digest, Sha256};
use tachy_contract_ref::{SignedBinding, canonical_digest};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferError {
    Source,
    Revoked,
    Signature,
    Length,
    OverQuota,
    Digest,
    Offset,
    Scope,
}

/// Independently resolved registry and authorization facts. No part of the
/// trust anchor, granted domain or budget should come from a browser request.
pub struct TransferPolicy<'a> {
    pub source: &'a str,
    pub revision: &'a str,
    pub binding: SignedBinding<'a>,
    pub public_key: &'a [u8; 32],
    pub revoked: bool,
    pub maximum_bytes: usize,
}

pub struct SignedPackage<'a> {
    pub source: &'a str,
    pub revision: &'a str,
    pub binding: SignedBinding<'a>,
    pub signature: &'a [u8; 64],
    pub length: usize,
}

pub fn sha256(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

impl SignedPackage<'_> {
    fn authorize(&self, policy: &TransferPolicy<'_>, now_ms: u64) -> Result<String, TransferError> {
        if self.source.is_empty()
            || self.revision.is_empty()
            || self.source != policy.source
            || self.revision != policy.revision
        {
            return Err(TransferError::Source);
        }
        if policy.revoked {
            return Err(TransferError::Revoked);
        }
        if self.length == 0 {
            return Err(TransferError::Length);
        }
        if self.length > policy.maximum_bytes {
            return Err(TransferError::OverQuota);
        }
        if self.binding != policy.binding {
            return Err(TransferError::Scope);
        }
        self.binding
            .verify(&policy.binding, policy.public_key, self.signature, now_ms)
            .map_err(|_| TransferError::Signature)?;
        let scope = self
            .binding
            .scope
            .digest()
            .map_err(|_| TransferError::Scope)?;
        canonical_digest(
            "artifact/quarantine/v1",
            &[
                scope.as_bytes(),
                self.source.as_bytes(),
                self.revision.as_bytes(),
                self.binding.subject_digest.as_bytes(),
                self.binding.issuer.as_bytes(),
                self.binding.audience.as_bytes(),
                &self.binding.revocation_epoch.to_be_bytes(),
                policy.public_key,
            ],
        )
        .map_err(|_| TransferError::Scope)
    }

    /// The caller cannot skip over a missing range or substitute a retained
    /// prefix from a changed version. The local fixture has a bounded source.
    pub fn next_range<'a>(
        &self,
        policy: &TransferPolicy<'_>,
        now_ms: u64,
        source: &'a [u8],
        retained: &[u8],
        limit: usize,
    ) -> Result<(String, &'a [u8]), TransferError> {
        let key = self.verify_complete(policy, now_ms, source)?;
        if limit == 0 || retained.len() >= self.length || !source.starts_with(retained) {
            return Err(TransferError::Offset);
        }
        let end = retained.len().saturating_add(limit).min(self.length);
        Ok((key, &source[retained.len()..end]))
    }

    /// Recompute from the bytes held in isolation, even after an earlier
    /// successful check. The address alone never authorizes a cache hit.
    pub fn verify_complete(
        &self,
        policy: &TransferPolicy<'_>,
        now_ms: u64,
        cached: &[u8],
    ) -> Result<String, TransferError> {
        let key = self.authorize(policy, now_ms)?;
        if cached.len() != self.length {
            return Err(TransferError::Length);
        }
        if sha256(cached) != self.binding.subject_digest {
            return Err(TransferError::Digest);
        }
        Ok(key)
    }
}
