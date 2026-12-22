//! Deterministic policy and approval state machine for local Console tests.
//!
//! The policy crate never executes a command. It decides whether a proposal may
//! become a command and records the approval state needed by Loom.

#![forbid(unsafe_code)]

pub mod tenancy;

use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Mutex};
use tachy_contract_ref::valid_identifier;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PolicyError {
    MissingReason,
    MissingSubject,
    Expired,
    StaleVersion,
    ModelCannotDirectlyExecute,
    ApprovalRequired,
    DuplicateApproval,
    SamePrincipalApproval,
    HumanApprovalRequired,
    InvalidState,
    InvalidAction,
}

impl fmt::Display for PolicyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for PolicyError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrincipalType {
    Node,
    Human,
    ModelAgent,
    Service,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Principal {
    pub principal_type: PrincipalType,
    pub id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RiskLevel {
    Low,
    Medium,
    High,
    Critical,
}

impl RiskLevel {
    pub fn required_approvals(self) -> usize {
        match self {
            Self::High | Self::Critical => 2,
            Self::Low | Self::Medium => 1,
        }
    }

    fn check_reviewer(
        self,
        proposer_id: &str,
        kind: PrincipalType,
        reviewer_id: &str,
    ) -> Result<(), PolicyError> {
        if !valid_identifier(reviewer_id) || !valid_identifier(proposer_id) {
            return Err(PolicyError::MissingSubject);
        }
        match kind {
            PrincipalType::Node => return Err(PolicyError::InvalidAction),
            PrincipalType::ModelAgent => return Err(PolicyError::ModelCannotDirectlyExecute),
            _ => {}
        }
        if kind != PrincipalType::Human {
            return Err(PolicyError::HumanApprovalRequired);
        }
        if reviewer_id == proposer_id {
            return Err(PolicyError::SamePrincipalApproval);
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandAction {
    PauseRun,
    ResumeRun,
    CancelRun,
    RequeueRun,
    MigrateRun,
    QuarantineProvider,
    RevokeProfile,
    DrainCell,
    EmergencyStop,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProposalState {
    Proposed,
    PolicyChecked,
    AwaitingHuman,
    Approved,
    Rejected,
    Revoked,
    Executing,
    Verified,
    Uncertain,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ControlProposal {
    pub proposal_id: String,
    pub principal: Principal,
    pub subject_ref: String,
    pub action: CommandAction,
    pub target_version: String,
    pub risk: RiskLevel,
    pub confidence_milli: u16,
    pub rollback: String,
    pub policy_revision: String,
    pub expires_at_ms: u64,
    pub state: ProposalState,
}

impl ControlProposal {
    pub fn new(
        proposal_id: impl Into<String>,
        principal: Principal,
        subject_ref: impl Into<String>,
        action: CommandAction,
        target_version: impl Into<String>,
        risk: RiskLevel,
        expires_at_ms: u64,
    ) -> Self {
        Self {
            proposal_id: proposal_id.into(),
            principal,
            subject_ref: subject_ref.into(),
            action,
            target_version: target_version.into(),
            risk,
            confidence_milli: 0,
            rollback: "replay_or_explicit_failure".into(),
            policy_revision: "policy-local-v1".into(),
            expires_at_ms,
            state: ProposalState::Proposed,
        }
    }

    pub fn policy_check(&mut self, now_ms: u64, current_version: &str) -> Result<(), PolicyError> {
        if self.principal.principal_type == PrincipalType::Node {
            return Err(PolicyError::InvalidAction);
        }
        if self.proposal_id.starts_with("preview:") || self.subject_ref.starts_with("preview:") {
            return Err(PolicyError::InvalidAction);
        }
        if !valid_identifier(&self.proposal_id)
            || !valid_identifier(&self.principal.id)
            || !valid_identifier(&self.subject_ref)
            || !valid_identifier(&self.policy_revision)
            || !valid_identifier(&self.target_version)
            || self.rollback.trim().is_empty()
        {
            return Err(PolicyError::MissingSubject);
        }
        if now_ms >= self.expires_at_ms {
            return Err(PolicyError::Expired);
        }
        if self.target_version != current_version {
            return Err(PolicyError::StaleVersion);
        }
        if matches!(self.principal.principal_type, PrincipalType::ModelAgent) {
            self.state = ProposalState::PolicyChecked;
            return Ok(());
        }
        self.state = match self.risk {
            RiskLevel::Low | RiskLevel::Medium => ProposalState::PolicyChecked,
            RiskLevel::High | RiskLevel::Critical => ProposalState::AwaitingHuman,
        };
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApprovalDecision {
    pub approval_id: String,
    pub proposal_id: String,
    pub principal: Principal,
    pub approved: bool,
    pub expected_version: String,
    pub expires_at_ms: u64,
}

/// The legacy simulator cannot mint a Console grant or issue a command.
/// Keep an exact copy so a caller editing a public field or replaying a stale
/// state cannot transfer votes or skip a transition. Clones share this ledger.
#[derive(Debug)]
struct LocalReview {
    proposal: ControlProposal,
    approvals: Vec<(String, String)>,
    earliest_expiry_ms: u64,
    last_change_ms: u64,
}

impl LocalReview {
    fn check(&self, proposal: &ControlProposal, now_ms: u64) -> Result<(), PolicyError> {
        if &self.proposal != proposal {
            return Err(PolicyError::StaleVersion);
        }
        if now_ms < self.last_change_ms || now_ms >= self.earliest_expiry_ms {
            return Err(PolicyError::Expired);
        }
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct PolicyEngine {
    pub current_version: String,
    reviews: Arc<Mutex<HashMap<String, LocalReview>>>,
}

impl PolicyEngine {
    pub fn new(current_version: impl Into<String>) -> Self {
        Self {
            current_version: current_version.into(),
            reviews: Arc::default(),
        }
    }

    pub fn approve(
        &mut self,
        proposal: &mut ControlProposal,
        decision: ApprovalDecision,
        now_ms: u64,
    ) -> Result<(), PolicyError> {
        if proposal.proposal_id != decision.proposal_id
            || proposal.target_version != decision.expected_version
            || proposal.target_version != self.current_version
        {
            return Err(PolicyError::StaleVersion);
        }
        if now_ms >= decision.expires_at_ms || now_ms >= proposal.expires_at_ms {
            return Err(PolicyError::Expired);
        }
        if !matches!(
            proposal.state,
            ProposalState::AwaitingHuman | ProposalState::PolicyChecked
        ) || !valid_identifier(&decision.approval_id)
        {
            return Err(PolicyError::InvalidState);
        }
        proposal.risk.check_reviewer(
            &proposal.principal.id,
            decision.principal.principal_type,
            &decision.principal.id,
        )?;
        let mut ledger = self.reviews.lock().map_err(|_| PolicyError::InvalidState)?;
        if let Some(review) = ledger.get(&proposal.proposal_id) {
            review.check(proposal, now_ms)?;
            if review
                .approvals
                .iter()
                .any(|(id, actor)| id == &decision.approval_id || actor == &decision.principal.id)
            {
                return Err(PolicyError::DuplicateApproval);
            }
        } else {
            let mut expected = proposal.clone();
            expected.policy_check(now_ms, &self.current_version)?;
            if expected.state != proposal.state {
                return Err(PolicyError::InvalidState);
            }
        }
        let review = ledger
            .entry(proposal.proposal_id.clone())
            .or_insert_with(|| LocalReview {
                proposal: proposal.clone(),
                approvals: Vec::new(),
                earliest_expiry_ms: proposal.expires_at_ms,
                last_change_ms: now_ms,
            });
        review.earliest_expiry_ms = review.earliest_expiry_ms.min(decision.expires_at_ms);
        review.last_change_ms = now_ms;
        proposal.state = if decision.approved {
            review
                .approvals
                .push((decision.approval_id, decision.principal.id));
            if review.approvals.len() >= proposal.risk.required_approvals() {
                ProposalState::Approved
            } else {
                ProposalState::AwaitingHuman
            }
        } else {
            ProposalState::Rejected
        };
        review.proposal.state = proposal.state;
        Ok(())
    }

    pub fn begin_execution(
        &self,
        proposal: &mut ControlProposal,
        now_ms: u64,
        target_version: &str,
    ) -> Result<(), PolicyError> {
        if now_ms >= proposal.expires_at_ms {
            return Err(PolicyError::Expired);
        }
        if target_version != self.current_version || target_version != proposal.target_version {
            return Err(PolicyError::StaleVersion);
        }
        if proposal.state != ProposalState::Approved {
            return Err(PolicyError::ApprovalRequired);
        }
        let mut ledger = self.reviews.lock().map_err(|_| PolicyError::InvalidState)?;
        let review = ledger
            .get_mut(&proposal.proposal_id)
            .ok_or(PolicyError::ApprovalRequired)?;
        review.check(proposal, now_ms)?;
        if review.approvals.len() < proposal.risk.required_approvals() {
            return Err(PolicyError::ApprovalRequired);
        }
        proposal.state = ProposalState::Executing;
        review.proposal.state = proposal.state;
        review.last_change_ms = now_ms;
        Ok(())
    }

    pub fn verify(
        &self,
        proposal: &mut ControlProposal,
        verified: bool,
    ) -> Result<(), PolicyError> {
        let mut ledger = self.reviews.lock().map_err(|_| PolicyError::InvalidState)?;
        let review = ledger
            .get_mut(&proposal.proposal_id)
            .ok_or(PolicyError::InvalidState)?;
        if proposal.state != ProposalState::Executing
            || review.proposal != *proposal
            || proposal.target_version != self.current_version
        {
            return Err(PolicyError::InvalidState);
        }
        proposal.state = if verified {
            ProposalState::Verified
        } else {
            ProposalState::Uncertain
        };
        review.proposal.state = proposal.state;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn human(id: &str) -> Principal {
        Principal {
            principal_type: PrincipalType::Human,
            id: id.into(),
        }
    }

    fn model() -> Principal {
        Principal {
            principal_type: PrincipalType::ModelAgent,
            id: "model-1".into(),
        }
    }

    #[test]
    fn model_proposal_requires_human_approval_before_execution() {
        let mut engine = PolicyEngine::new("v1");
        let mut proposal = ControlProposal::new(
            "p1",
            model(),
            "run:1",
            CommandAction::PauseRun,
            "v1",
            RiskLevel::Low,
            100,
        );
        proposal.policy_check(10, "v1").unwrap();
        assert_eq!(proposal.state, ProposalState::PolicyChecked);
        assert_eq!(
            engine.begin_execution(&mut proposal, 10, "v1"),
            Err(PolicyError::ApprovalRequired)
        );
        let decision = ApprovalDecision {
            approval_id: "a1".into(),
            proposal_id: "p1".into(),
            principal: human("operator-1"),
            approved: true,
            expected_version: "v1".into(),
            expires_at_ms: 100,
        };
        engine.approve(&mut proposal, decision, 20).unwrap();
        engine.begin_execution(&mut proposal, 21, "v1").unwrap();
        engine.verify(&mut proposal, true).unwrap();
        assert_eq!(proposal.state, ProposalState::Verified);
    }

    #[test]
    fn model_cannot_approve_itself() {
        let mut engine = PolicyEngine::new("v1");
        let mut proposal = ControlProposal::new(
            "p1",
            model(),
            "run:1",
            CommandAction::CancelRun,
            "v1",
            RiskLevel::High,
            100,
        );
        proposal.policy_check(10, "v1").unwrap();
        let decision = ApprovalDecision {
            approval_id: "a1".into(),
            proposal_id: "p1".into(),
            principal: model(),
            approved: true,
            expected_version: "v1".into(),
            expires_at_ms: 100,
        };
        assert_eq!(
            engine.approve(&mut proposal, decision, 20),
            Err(PolicyError::ModelCannotDirectlyExecute)
        );
    }

    #[test]
    fn stale_and_expired_approval_is_rejected() {
        let mut engine = PolicyEngine::new("v1");
        let mut proposal = ControlProposal::new(
            "p1",
            human("operator"),
            "run:1",
            CommandAction::MigrateRun,
            "v1",
            RiskLevel::High,
            100,
        );
        assert_eq!(
            proposal.policy_check(10, "v0"),
            Err(PolicyError::StaleVersion)
        );
        proposal.policy_check(10, "v1").unwrap();
        let decision = ApprovalDecision {
            approval_id: "a1".into(),
            proposal_id: "p1".into(),
            principal: human("operator"),
            approved: true,
            expected_version: "v1".into(),
            expires_at_ms: 100,
        };
        assert_eq!(
            engine.approve(&mut proposal, decision, 100),
            Err(PolicyError::Expired)
        );
    }

    #[test]
    fn duplicate_human_approval_is_rejected() {
        let mut engine = PolicyEngine::new("v1");
        let mut proposal = ControlProposal::new(
            "p1",
            human("operator"),
            "run:1",
            CommandAction::DrainCell,
            "v1",
            RiskLevel::High,
            100,
        );
        proposal.policy_check(10, "v1").unwrap();
        let decision = ApprovalDecision {
            approval_id: "a1".into(),
            proposal_id: "p1".into(),
            principal: human("reviewer"),
            approved: true,
            expected_version: "v1".into(),
            expires_at_ms: 100,
        };
        engine.approve(&mut proposal, decision.clone(), 20).unwrap();
        assert_eq!(
            engine.approve(&mut proposal, decision, 21),
            Err(PolicyError::DuplicateApproval)
        );
    }

    #[test]
    fn high_risk_proposal_requires_two_distinct_humans() {
        let mut engine = PolicyEngine::new("v1");
        let mut proposal = ControlProposal::new(
            "p1",
            human("operator"),
            "run:1",
            CommandAction::DrainCell,
            "v1",
            RiskLevel::High,
            100,
        );
        proposal.policy_check(10, "v1").unwrap();
        let first = ApprovalDecision {
            approval_id: "a1".into(),
            proposal_id: "p1".into(),
            principal: human("reviewer-1"),
            approved: true,
            expected_version: "v1".into(),
            expires_at_ms: 100,
        };
        engine.approve(&mut proposal, first, 20).unwrap();
        assert_eq!(
            engine.begin_execution(&mut proposal, 21, "v1"),
            Err(PolicyError::ApprovalRequired)
        );
        let second = ApprovalDecision {
            approval_id: "a2".into(),
            proposal_id: "p1".into(),
            principal: human("reviewer-2"),
            approved: true,
            expected_version: "v1".into(),
            expires_at_ms: 100,
        };
        engine.approve(&mut proposal, second, 22).unwrap();
        engine.begin_execution(&mut proposal, 23, "v1").unwrap();
    }

    #[test]
    fn high_risk_proposal_rejects_service_and_self_approval() {
        let mut engine = PolicyEngine::new("v1");
        let mut proposal = ControlProposal::new(
            "p1",
            human("operator"),
            "run:1",
            CommandAction::EmergencyStop,
            "v1",
            RiskLevel::Critical,
            100,
        );
        proposal.policy_check(10, "v1").unwrap();
        let service = ApprovalDecision {
            approval_id: "a1".into(),
            proposal_id: "p1".into(),
            principal: Principal {
                principal_type: PrincipalType::Service,
                id: "automation".into(),
            },
            approved: true,
            expected_version: "v1".into(),
            expires_at_ms: 100,
        };
        assert_eq!(
            engine.approve(&mut proposal, service, 20),
            Err(PolicyError::HumanApprovalRequired)
        );
        let self_approval = ApprovalDecision {
            approval_id: "a2".into(),
            proposal_id: "p1".into(),
            principal: human("operator"),
            approved: true,
            expected_version: "v1".into(),
            expires_at_ms: 100,
        };
        assert_eq!(
            engine.approve(&mut proposal, self_approval, 20),
            Err(PolicyError::SamePrincipalApproval)
        );
    }

    #[test]
    fn local_decisions_match_the_full_proposal_and_expire_at_the_earliest_deadline() {
        let mut engine = PolicyEngine::new("v1");
        let mut cmd = ControlProposal::new(
            "p1",
            human("owner"),
            "run:1",
            CommandAction::PauseRun,
            "v1",
            RiskLevel::High,
            100,
        );
        cmd.policy_check(1, "v1").unwrap();
        let first = ApprovalDecision {
            approval_id: "first".into(),
            proposal_id: "p1".into(),
            principal: human("alice"),
            approved: true,
            expected_version: "v1".into(),
            expires_at_ms: 20,
        };
        let second = ApprovalDecision {
            approval_id: "second".into(),
            principal: human("bob"),
            expires_at_ms: 80,
            ..first.clone()
        };
        engine.approve(&mut cmd, first.clone(), 3).unwrap();
        let mut edited = cmd.clone();
        edited.action = CommandAction::CancelRun;
        assert_eq!(
            engine.approve(&mut edited, second.clone(), 4),
            Err(PolicyError::StaleVersion)
        );
        let mut repeated = second.clone();
        repeated.approval_id = first.approval_id;
        assert_eq!(
            engine.approve(&mut cmd, repeated, 4),
            Err(PolicyError::DuplicateApproval)
        );
        engine.approve(&mut cmd, second, 5).unwrap();
        let mut changed = cmd.clone();
        changed.policy_revision = "policy-other".into();
        assert_eq!(
            engine.begin_execution(&mut changed, 6, "v1"),
            Err(PolicyError::StaleVersion)
        );
        assert_eq!(
            engine.begin_execution(&mut cmd, 20, "v1"),
            Err(PolicyError::Expired)
        );
    }

    #[test]
    fn local_simulation_rejects_forged_state_replay_and_non_independent_votes() {
        let mut engine = PolicyEngine::new("old");
        let mut cmd = ControlProposal::new(
            "p1",
            human("owner"),
            "run:1",
            CommandAction::PauseRun,
            "v1",
            RiskLevel::Low,
            100,
        );
        cmd.policy_check(1, "v1").unwrap();
        let mut decision = ApprovalDecision {
            approval_id: "first".into(),
            proposal_id: "p1".into(),
            principal: human("alice"),
            approved: true,
            expected_version: "v1".into(),
            expires_at_ms: 20,
        };
        assert_eq!(
            engine.approve(&mut cmd, decision.clone(), 3),
            Err(PolicyError::StaleVersion)
        );
        engine.current_version = "v1".into();
        for subject in [
            human("owner"),
            human(""),
            human(" alice"),
            model(),
            Principal {
                principal_type: PrincipalType::Service,
                id: "observer".into(),
            },
        ] {
            let mut invalid = decision.clone();
            invalid.principal = subject;
            assert!(engine.approve(&mut cmd, invalid.clone(), 4).is_err());
            invalid.approved = false;
            assert!(engine.approve(&mut cmd, invalid, 4).is_err());
            assert_eq!(cmd.state, ProposalState::PolicyChecked);
        }
        let mut forged = cmd.clone();
        forged.state = ProposalState::Executing;
        assert!(engine.verify(&mut forged, true).is_err());
        engine.approve(&mut cmd, decision.clone(), 5).unwrap();
        let mut copy = cmd.clone();
        engine.begin_execution(&mut cmd, 6, "v1").unwrap();
        assert!(engine.clone().begin_execution(&mut copy, 6, "v1").is_err());
        engine.verify(&mut cmd, false).unwrap();
        assert_eq!(cmd.state, ProposalState::Uncertain);
        copy.state = ProposalState::Executing;
        assert!(engine.verify(&mut copy, true).is_err());
        decision.approved = false;
        copy.state = ProposalState::PolicyChecked;
        assert!(engine.approve(&mut copy, decision, 8).is_err());
    }
}
