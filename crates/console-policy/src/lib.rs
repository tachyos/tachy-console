//! Deterministic policy and approval state machine for local Console tests.
//!
//! The policy crate never executes a command. It decides whether a proposal may
//! become a command and records the approval state needed by Loom.

#![forbid(unsafe_code)]

use std::collections::HashSet;
use std::fmt;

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
        if self.subject_ref.is_empty() || self.rollback.is_empty() {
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

#[derive(Debug, Clone)]
pub struct PolicyEngine {
    pub current_version: String,
    approvals: HashSet<(String, String)>,
}

impl PolicyEngine {
    pub fn new(current_version: impl Into<String>) -> Self {
        Self {
            current_version: current_version.into(),
            approvals: HashSet::new(),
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
        {
            return Err(PolicyError::StaleVersion);
        }
        if now_ms >= decision.expires_at_ms || now_ms >= proposal.expires_at_ms {
            return Err(PolicyError::Expired);
        }
        if !matches!(
            proposal.state,
            ProposalState::AwaitingHuman | ProposalState::PolicyChecked
        ) {
            return Err(PolicyError::InvalidState);
        }
        if !decision.approved {
            proposal.state = ProposalState::Rejected;
            return Ok(());
        }
        if matches!(decision.principal.principal_type, PrincipalType::ModelAgent) {
            return Err(PolicyError::ModelCannotDirectlyExecute);
        }
        if matches!(proposal.risk, RiskLevel::High | RiskLevel::Critical) {
            if !matches!(decision.principal.principal_type, PrincipalType::Human) {
                return Err(PolicyError::HumanApprovalRequired);
            }
            if decision.principal.id == proposal.principal.id {
                return Err(PolicyError::SamePrincipalApproval);
            }
        }
        let key = (proposal.proposal_id.clone(), decision.principal.id.clone());
        if !self.approvals.insert(key) {
            return Err(PolicyError::DuplicateApproval);
        }
        let approvals = self
            .approvals
            .iter()
            .filter(|(proposal_id, _)| proposal_id == &proposal.proposal_id)
            .count();
        let required = match proposal.risk {
            RiskLevel::High | RiskLevel::Critical => 2,
            RiskLevel::Low | RiskLevel::Medium => 1,
        };
        proposal.state = if approvals >= required {
            ProposalState::Approved
        } else {
            ProposalState::AwaitingHuman
        };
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
        let approvals = self
            .approvals
            .iter()
            .filter(|(proposal_id, _)| proposal_id == &proposal.proposal_id)
            .count();
        let required = match proposal.risk {
            RiskLevel::High | RiskLevel::Critical => 2,
            RiskLevel::Low | RiskLevel::Medium => 1,
        };
        if approvals < required {
            return Err(PolicyError::ApprovalRequired);
        }
        proposal.state = ProposalState::Executing;
        Ok(())
    }

    pub fn verify(
        &self,
        proposal: &mut ControlProposal,
        verified: bool,
    ) -> Result<(), PolicyError> {
        if proposal.state != ProposalState::Executing {
            return Err(PolicyError::InvalidState);
        }
        proposal.state = if verified {
            ProposalState::Verified
        } else {
            ProposalState::Uncertain
        };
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
}
