//! Server-owned directory for the explicitly enabled local exercise.
//! No deserialization of principals, memberships, roles or delegations.
use crate::{PrincipalType, RiskLevel};
use std::sync::Arc;
use tachy_console_contracts::tenancy::{Query, Scope};
use tachy_contract_ref::canonical_digest;

const ISSUER: &str = "tachy-console:synthetic-directory";
const AUDIENCE: &str = "tachy-console:synthetic-preview";
const OPERATOR: &str = "human:operator";
const SESSION_MS: u64 = 900_000;
const DELEGATION_MS: u64 = 300_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reviewer {
    First,
    Second,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Select,
    Read(Query),
    ReadQuality,
    Export(Query),
    Subscribe(Query),
    Propose,
    Review,
}

impl Action {
    fn purpose(self) -> &'static str {
        match self {
            Self::Select => "select",
            Self::Propose => "propose",
            Self::ReadQuality => "read-quality",
            Self::Export(Query::Providers) => "export-providers",
            Self::Export(Query::Completions) => "export-completions",
            Self::Export(Query::Audit) => "export-audit",
            Self::Subscribe(Query::Providers) => "subscribe-providers",
            Self::Subscribe(Query::Completions) => "subscribe-completions",
            Self::Subscribe(Query::Audit) => "subscribe-audit",
            Self::Export(_) | Self::Subscribe(_) => "unsupported-delivery",
            Self::Review => "preview-review",
            Self::Read(Query::Overview) => "overview",
            Self::Read(Query::Nodes) => "nodes",
            Self::Read(Query::Providers) => "providers",
            Self::Read(Query::Routes) => "routes",
            Self::Read(Query::Completions) => "completions",
            Self::Read(Query::Audit) => "audit",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccessError {
    Denied,
    Invalid,
    Conflict,
    Capacity,
}

/// Only Directory creates this capability. Other directory instances, even
/// with the same synthetic data and clock, cannot use it.
pub struct Subject {
    directory: Arc<()>,
    kind: PrincipalType,
    reviewer: Option<Reviewer>,
    issuer: &'static str,
    audience: &'static str,
    issued_at_ms: u64,
    expires_at_ms: u64,
}

impl Subject {
    pub fn id(&self) -> &'static str {
        match self.kind {
            PrincipalType::Human => match self.reviewer {
                None => OPERATOR,
                Some(Reviewer::First) => "human:reviewer-east",
                Some(Reviewer::Second) => "human:reviewer-west",
            },
            PrincipalType::ModelAgent => "model:planner",
            PrincipalType::Service => "service:observer",
            PrincipalType::Node => "node:unassigned",
        }
    }
    pub fn expires_at_ms(&self) -> u64 {
        self.expires_at_ms
    }
}

pub struct Grant {
    pub authorization_digest: String,
    pub expires_at_ms: u64,
    pub restricted_target: Option<&'static str>,
}

pub struct Directory {
    identity: Arc<()>,
    since_ms: u64,
    scopes: [Scope; 3],
    revoked: Vec<PrincipalType>,
    retired: bool,
    revoked_reviewers: Vec<Reviewer>,
}

impl Directory {
    pub fn synthetic(since_ms: u64) -> Self {
        let scope = |tenant: &str, project: &str, domain: &str| Scope {
            tenant_id: tenant.into(),
            project_id: project.into(),
            isolation_domain: domain.into(),
            policy_revision: "policy-17".into(),
        };
        Self {
            identity: Arc::new(()),
            since_ms,
            scopes: [
                scope("tenant-a", "campus", "campus-retrieval"),
                scope("tenant-a", "archive", "archive-private"),
                scope("tenant-b", "campus", "campus-retrieval"),
            ],
            revoked: vec![],
            retired: false,
            revoked_reviewers: vec![],
        }
    }

    /// Provisioning surface for the local process, never exposed by HTTP.
    pub fn issue(&self, kind: PrincipalType, now: u64) -> Result<Subject, AccessError> {
        let ttl = if kind == PrincipalType::Human {
            SESSION_MS
        } else {
            DELEGATION_MS
        };
        let subject = Subject {
            directory: self.identity.clone(),
            kind,
            reviewer: None,
            issuer: ISSUER,
            audience: AUDIENCE,
            issued_at_ms: now,
            expires_at_ms: self.since_ms.saturating_add(ttl),
        };
        self.memberships(&subject, now)?;
        Ok(subject)
    }

    /// Synthetic directory provisioning, inaccessible from wire requests.
    pub fn issue_reviewer(&self, who: Reviewer, now: u64) -> Result<Subject, AccessError> {
        let mut subject = self.issue(PrincipalType::Human, now)?;
        subject.reviewer = Some(who);
        self.memberships(&subject, now)?;
        Ok(subject)
    }

    pub fn revoke_reviewer(&mut self, who: Reviewer) {
        if !self.revoked_reviewers.contains(&who) {
            self.revoked_reviewers.push(who);
        }
    }

    /// All local fixtures share a single revision. Retire it fail-closed.
    pub fn retire_policy_revision(&mut self, revision: &str) -> Result<(), AccessError> {
        if self.retired || !self.scopes.iter().all(|s| s.policy_revision == revision) {
            return Err(AccessError::Denied);
        }
        self.retired = true;
        Ok(())
    }

    pub fn revoke(&mut self, kind: PrincipalType) {
        if !self.revoked.contains(&kind) {
            self.revoked.push(kind);
        }
    }

    pub fn scope_catalog(&self) -> &[Scope] {
        &self.scopes
    }

    pub fn memberships(&self, s: &Subject, now: u64) -> Result<&[Scope], AccessError> {
        if !Arc::ptr_eq(&self.identity, &s.directory)
            || s.issuer != ISSUER
            || s.audience != AUDIENCE
            || now < self.since_ms
            || now < s.issued_at_ms
            || now >= s.expires_at_ms
            || self.retired
            || s.reviewer
                .is_some_and(|r| self.revoked_reviewers.contains(&r))
            || self.revoked.contains(&s.kind)
            || self.revoked.contains(&PrincipalType::Human)
        {
            return Err(AccessError::Denied);
        }
        match s.kind {
            PrincipalType::Human if s.reviewer.is_some() => Ok(&self.scopes[..1]),
            PrincipalType::Human => Ok(&self.scopes),
            // Only the first project has a delegation, from the human operator.
            PrincipalType::ModelAgent | PrincipalType::Service => Ok(&self.scopes[..1]),
            PrincipalType::Node => Err(AccessError::Denied),
        }
    }

    pub fn review_grant(
        &self,
        proposer: &Subject,
        reviewer: &Subject,
        scope: &Scope,
        now: u64,
    ) -> Result<Grant, AccessError> {
        self.authorize(proposer, scope, Action::Propose, now)?;
        RiskLevel::High
            .check_reviewer(proposer.id(), reviewer.kind, reviewer.id())
            .map_err(|_| AccessError::Denied)?;
        self.authorize(reviewer, scope, Action::Review, now)
    }

    /// Re-evaluate membership, the issuer, audience, action and the delegator
    /// on every operation, including a cache hit or an identical retry.
    pub fn authorize(
        &self,
        s: &Subject,
        scope: &Scope,
        action: Action,
        now: u64,
    ) -> Result<Grant, AccessError> {
        if !self.memberships(s, now)?.contains(scope) {
            return Err(AccessError::Denied);
        }
        let (delegation, restricted_target) = match (s.kind, action) {
            (PrincipalType::Human, Action::Select | Action::Review) if s.reviewer.is_some() => {
                ("independent-reviewer", None)
            }
            (PrincipalType::Human, _) if s.reviewer.is_some() || action == Action::Review => {
                return Err(AccessError::Denied);
            }
            // The synthetic operator's delivery policy is separate from
            // ordinary view access. Match the entire server-owned scope.
            (PrincipalType::Human, Action::Export(q) | Action::Subscribe(q)) => {
                let allowed = match q {
                    Query::Providers => {
                        scope == &self.scopes[0]
                            || scope == &self.scopes[2]
                            || (scope == &self.scopes[1] && matches!(action, Action::Subscribe(_)))
                    }
                    Query::Completions | Query::Audit => scope == &self.scopes[0],
                    _ => false,
                };
                if !allowed {
                    return Err(AccessError::Denied);
                }
                ("direct-delivery:v1", None)
            }
            (PrincipalType::Human, _) => ("direct", None),
            (PrincipalType::Service, Action::Subscribe(Query::Completions))
                if scope == &self.scopes[0] =>
            {
                ("delegation:completion-subscription:v1", None)
            }
            (
                PrincipalType::ModelAgent,
                Action::Select
                | Action::Propose
                | Action::ReadQuality
                | Action::Read(Query::Overview),
            ) => ("delegation:planner:v1", Some("m6-local")),
            (
                PrincipalType::Service,
                Action::Select
                | Action::Read(Query::Overview | Query::Providers | Query::Completions),
            ) => ("delegation:observer:v1", None),
            _ => return Err(AccessError::Denied),
        };
        let scope_digest = scope.digest().map_err(|_| AccessError::Denied)?;
        let digest = canonical_digest(
            "console/authorization/v1",
            &[
                ISSUER.as_bytes(),
                AUDIENCE.as_bytes(),
                scope_digest.as_bytes(),
                s.id().as_bytes(),
                if s.reviewer.is_some() {
                    ISSUER.as_bytes()
                } else {
                    OPERATOR.as_bytes()
                },
                delegation.as_bytes(),
                action.purpose().as_bytes(),
                restricted_target.unwrap_or("scope-grant").as_bytes(),
                &self.since_ms.to_be_bytes(),
                &s.expires_at_ms.to_be_bytes(),
            ],
        )
        .map_err(|_| AccessError::Denied)?;
        Ok(Grant {
            authorization_digest: digest,
            expires_at_ms: s.expires_at_ms,
            restricted_target,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn synthetic_deliveries_require_explicit_scope_and_action_grants() {
        let dir = Directory::synthetic(10);
        let mut s = dir.issue(PrincipalType::Human, 10).unwrap();
        let [campus, archive, other] = &dir.scopes;
        let grant = |s: &Subject, scope: &Scope, action| {
            dir.authorize(s, scope, action, 10)
                .map(|g| g.authorization_digest)
        };
        let mut decisions = std::collections::HashSet::new();
        for q in [Query::Providers, Query::Completions, Query::Audit] {
            for permission in [Action::Read(q), Action::Export(q), Action::Subscribe(q)] {
                assert!(decisions.insert(grant(&s, campus, permission).unwrap()));
            }
            if q != Query::Providers {
                assert!(grant(&s, other, Action::Export(q)).is_err());
                assert!(grant(&s, archive, Action::Subscribe(q)).is_err());
            }
        }
        for q in [Query::Overview, Query::Nodes, Query::Routes] {
            assert!(grant(&s, campus, Action::Read(q)).is_ok());
            assert!(grant(&s, campus, Action::Export(q)).is_err());
            assert!(grant(&s, campus, Action::Subscribe(q)).is_err());
        }
        assert!(grant(&s, archive, Action::Subscribe(Query::Providers)).is_ok());
        assert!(grant(&s, archive, Action::Export(Query::Providers)).is_err());
        let mut unknown = campus.clone();
        unknown.policy_revision = "policy-18".into();
        assert!(grant(&s, &unknown, Action::Export(Query::Providers)).is_err());
        s.audience = "other";
        assert!(grant(&s, campus, Action::Subscribe(Query::Providers)).is_err());
        assert!(grant(&s, campus, Action::Export(Query::Providers)).is_err());
    }
    #[test]
    fn wrong_audience_issuer_scope_and_delegation_fail_closed() {
        let mut dir = Directory::synthetic(5);
        let mut s = dir.issue(PrincipalType::ModelAgent, 10).unwrap();
        let scope = dir.scopes[0].clone();
        let check = |dir: &Directory, s: &Subject, scope: &Scope, now| {
            dir.authorize(s, scope, Action::Propose, now).is_ok()
        };
        assert!(!check(&dir, &s, &scope, 9));
        assert!(check(&dir, &s, &scope, 10));
        assert!(!check(&dir, &s, &scope, s.expires_at_ms));
        s.audience = "other";
        assert!(!check(&dir, &s, &scope, 10));
        s.audience = AUDIENCE;
        s.issuer = "other";
        assert!(!check(&dir, &s, &scope, 10));
        s.issuer = ISSUER;
        let mut bad = scope.clone();
        bad.isolation_domain = "other".into();
        assert!(!check(&dir, &s, &bad, 10));
        bad = scope.clone();
        bad.policy_revision = "policy-16".into();
        assert!(!check(&dir, &s, &bad, 10));
        dir.revoke(PrincipalType::ModelAgent);
        assert!(!check(&dir, &s, &scope, 10));
    }
}
