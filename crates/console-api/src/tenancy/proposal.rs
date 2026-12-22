//! CT-T09. A local, synthetic overview briefing, delivered once per call.
//! No user text, retrieval payload, tool call or executable proposal enters
//! the API. The embedding server supplies the current clock on each read.
use super::{AccessError, Action, Console, Query, Session};
use std::{
    fmt::{self, Write},
    sync::{Arc, Weak},
};
use tachy_contract_ref::valid_identifier;

const CORE: &str = include_str!("../../../../prompts/defaults/core_principles_reminder.md");
const MAX_HISTORY: usize = 8;
const HISTORY_MS: u64 = 30_000;
const SNAPSHOT_MS: u64 = 600_000;

/// A weak identity only. Keeping a handle never keeps a session or its data
/// alive. There is no wire form or lookup by caller-supplied identifiers.
#[derive(Clone)]
pub struct OverviewHistory(Weak<()>);

impl fmt::Debug for OverviewHistory {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("OverviewHistory(..)")
    }
}

/// Read-only, per-delivery output. Never use this as a credential, a cache
/// entry, or proof that any proposed action has been authorized.
#[derive(PartialEq, Eq)]
pub struct ProposalContext {
    sections: [String; 6],
    history_len: usize,
    expires_at_ms: u64,
}

impl fmt::Debug for ProposalContext {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ProposalContext(..)")
    }
}

impl ProposalContext {
    pub fn sections(&self) -> &[String; 6] {
        &self.sections
    }
    pub fn history_len(&self) -> usize {
        self.history_len
    }
    pub fn expires_at_ms(&self) -> u64 {
        self.expires_at_ms
    }
    pub fn execution_allowed(&self) -> bool {
        false
    }
}

#[derive(PartialEq, Eq)]
struct Overview {
    authorization: String,
    observed_at_ms: u64,
    deadline: u64,
    token: &'static str,
    agent: &'static str,
}

pub(super) struct Entry {
    id: Arc<()>,
    overview: Overview,
    captured_at_ms: u64,
    expires_at_ms: u64,
}

impl Console {
    // The same partition and permission as query(Overview). No other view
    // contributes rows, counts, node addresses, tool results, or credentials.
    fn overview(&self, s: &Session, generation: u64, now: u64) -> Result<Overview, AccessError> {
        let scope = self.active_scope(s, generation, now)?;
        let grant =
            self.directory
                .authorize(&s.subject, scope, Action::Read(Query::Overview), now)?;
        let observed = self.views.observed_at_ms;
        let deadline = grant
            .expires_at_ms
            .min(observed.saturating_add(SNAPSHOT_MS));
        if now < observed || now >= deadline {
            return Err(AccessError::Denied);
        }
        let (rows, total) = self.views.page(scope, Query::Overview, 0, 2)?;
        let [token, agent] = rows.as_slice() else {
            return Err(AccessError::Denied);
        };
        if total != 2
            || token.object_id != "factory:token"
            || agent.object_id != "factory:agent"
            || token.cell != agent.cell
            || !valid_identifier(token.cell)
            || rows
                .iter()
                .any(|row| &row.scope != scope || row.status != "preview-only")
        {
            return Err(AccessError::Denied);
        }
        Ok(Overview {
            authorization: grant.authorization_digest,
            observed_at_ms: observed,
            deadline,
            token: token.status,
            agent: agent.status,
        })
    }

    /// Capture only the current, authorized summary. Selection clears this
    /// session's complete history, including when the same scope is reselected.
    pub fn capture_overview(
        &self,
        s: &mut Session,
        generation: u64,
        now: u64,
    ) -> Result<OverviewHistory, AccessError> {
        let overview = self.overview(s, generation, now)?;
        s.history.retain(|item| now < item.expires_at_ms);
        if s.history.len() >= MAX_HISTORY {
            return Err(AccessError::Capacity);
        }
        let id = Arc::new(());
        let handle = OverviewHistory(Arc::downgrade(&id));
        s.history.push(Entry {
            id,
            captured_at_ms: now,
            expires_at_ms: overview.deadline.min(now.saturating_add(HISTORY_MS)),
            overview,
        });
        Ok(handle)
    }

    /// Reauthorize the entire bounded batch before formatting any section.
    /// Different permissions, snapshots, old selections and foreign handles
    /// share a single denial with no partial output, offset or count.
    pub fn proposal_context(
        &self,
        s: &Session,
        generation: u64,
        history: &[OverviewHistory],
        now: u64,
    ) -> Result<ProposalContext, AccessError> {
        let source = self.overview(s, generation, now)?;
        if !(1..=MAX_HISTORY).contains(&history.len()) {
            return Err(AccessError::Denied);
        }
        let mut expires = source.deadline;
        let mut times = Vec::with_capacity(history.len());
        for (i, handle) in history.iter().enumerate() {
            let id = handle.0.upgrade().ok_or(AccessError::Denied)?;
            let item = s
                .history
                .iter()
                .find(|item| Arc::ptr_eq(&id, &item.id))
                .ok_or(AccessError::Denied)?;
            if item.overview != source
                || now < item.captured_at_ms
                || now >= item.expires_at_ms
                || history[..i].iter().any(|h| h.0.ptr_eq(&handle.0))
            {
                return Err(AccessError::Denied);
            }
            expires = expires.min(item.expires_at_ms);
            times.push(item.captured_at_ms);
        }

        let scope = s.current(generation)?;
        // This synthetic directory has a single operator, one initial
        // revocation generation and terminal revocation. A revoked principal,
        // delegator or retired revision cannot reach this point.
        let delegator = match s.subject() {
            "human:operator" => "none",
            "model:planner" | "service:observer" => "human:operator",
            _ => return Err(AccessError::Denied),
        };
        let caller = format!(
            "caller_identity_and_scope\nsubject={} delegator={delegator} tenant_id={} project_id={} isolation_domain={} policy_revision={} generation={generation} purpose=overview allowed_tools=[] expires_at_ms={expires} revocation_epoch=0",
            s.subject(),
            scope.tenant_id,
            scope.project_id,
            scope.isolation_domain,
            scope.policy_revision
        );
        let mut target = format!(
            "target_snapshot_and_version\nsource=synthetic-overview/v1 observed_at_ms={} token={} agent={}\nhistory=reference-only",
            source.observed_at_ms, source.token, source.agent
        );
        for t in times {
            write!(target, "\ncaptured_at_ms={t}").expect("writing to a String cannot fail");
        }
        Ok(ProposalContext {
            sections: [
                CORE.to_owned(),
                caller,
                target,
                "allowed_tools_and_scopes\nallowed_tools=[] scope=current-overview-only execution_allowed=false approval_allowed=false".into(),
                "task_instruction\n仅分析本次授权的合成概览。历史摘要只供参考。建议须注明目标、依据、版本、风险、预期收益、性能基线、回退与有效期。证据不足时注明未知。不得执行、自批、扩权、生成命令或外部链接。".into(),
                "output_schema\nfacts, reasoning_summary, proposal, risks, rollback, confidence, expires_at".into(),
            ],
            history_len: history.len(),
            expires_at_ms: expires,
        })
    }
}
