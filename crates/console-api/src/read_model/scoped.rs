//! Separate synthetic partitions. Legacy unscoped views are never joined here.
//! Missing owners, projects, or resource mappings result in denial.
use crate::tenancy::{AccessError, Query, Scope};
use serde::Serialize;
use std::collections::HashMap;
use tachy_console_contracts::PlanDraft;
use tachy_contract_ref::canonical_digest;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ScopedRow {
    pub scope: Scope,
    pub object_id: &'static str,
    pub cell: &'static str,
    pub status: &'static str,
}

struct Partition {
    cell: &'static str,
    nodes: &'static [&'static str],
    providers: &'static [&'static str],
    dataset: &'static str,
}

pub(crate) struct SyntheticViews {
    pub observed_at_ms: u64,
    by_owner: HashMap<Scope, Partition>,
}
impl SyntheticViews {
    pub fn new(scopes: &[Scope], observed_at_ms: u64) -> Self {
        let mut by_owner = HashMap::new();
        for scope in scopes {
            let partition = match (
                scope.tenant_id.as_str(),
                scope.project_id.as_str(),
                scope.isolation_domain.as_str(),
                scope.policy_revision.as_str(),
            ) {
                ("tenant-a", "campus", "campus-retrieval", "policy-17") => Partition {
                    cell: "cell-east",
                    nodes: &["m6-local", "spark-222-29-100-59"],
                    providers: &["provider:small", "provider:campus"],
                    dataset: "spec:token-input:v1",
                },
                ("tenant-a", "archive", "archive-private", "policy-17") => Partition {
                    cell: "cell-west",
                    nodes: &["archive-local"],
                    providers: &["provider:small"],
                    dataset: "spec:archive-input:v1",
                },
                ("tenant-b", "campus", "campus-retrieval", "policy-17") => Partition {
                    cell: "cell-west",
                    nodes: &["m6-local", "spark-222-29-100-59"],
                    providers: &["provider:small"],
                    dataset: "spec:token-input:v1",
                },
                _ => continue,
            };
            by_owner.insert(scope.clone(), partition);
        }
        Self {
            by_owner,
            observed_at_ms,
        }
    }

    pub fn resolve(
        &self,
        scope: &Scope,
        d: &PlanDraft,
        restricted_target: Option<&str>,
    ) -> Result<String, AccessError> {
        let partition = self.by_owner.get(scope).ok_or(AccessError::Denied)?;
        if d.model_artifact_ref != "catalog:model-small:v3"
            || d.requested_profile != "profile:small-model:bf16"
            || d.instruction_refs != ["doc:deployment-runbook:v1"]
            || d.data_spec_refs != [partition.dataset]
            || d.target_nodes.iter().enumerate().any(|(i, n)| {
                !partition.nodes.contains(&n.as_str())
                    || d.target_nodes[..i].contains(n)
                    || restricted_target.is_some_and(|id| id != n)
            })
        {
            return Err(AccessError::Denied);
        }
        canonical_digest(
            "console/resource-map/v1",
            &[
                scope.digest().map_err(|_| AccessError::Denied)?.as_bytes(),
                partition.cell.as_bytes(),
                partition.dataset.as_bytes(),
                d.model_artifact_ref.as_bytes(),
                d.requested_profile.as_bytes(),
                b"synthetic-resource-r1",
            ],
        )
        .map_err(|_| AccessError::Invalid)
    }

    pub fn page(
        &self,
        scope: &Scope,
        q: Query,
        offset: usize,
        limit: usize,
    ) -> Result<(Vec<ScopedRow>, usize), AccessError> {
        let partition = self.by_owner.get(scope).ok_or(AccessError::Denied)?;
        // Count and page only inside the authorized source partition.
        let (ids, status): (&[&'static str], _) = match q {
            Query::Overview => (&["factory:token", "factory:agent"], "preview-only"),
            Query::Nodes => (partition.nodes, "unobserved"),
            Query::Providers => (partition.providers, "unobserved"),
            Query::Routes => (&["route:example"], "not-dispatched"),
            Query::Completions => (&["completion:example"], "unverified"),
            Query::Audit => (&["audit:example"], "synthetic"),
        };
        let rows = ids
            .iter()
            .skip(offset)
            .take(limit)
            .map(|id| ScopedRow {
                scope: scope.clone(),
                object_id: id,
                cell: partition.cell,
                status,
            })
            .collect();
        Ok((rows, ids.len()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unknown_ownership_never_becomes_a_default_project() {
        let directory = tachy_console_policy::tenancy::Directory::synthetic(0);
        let views = SyntheticViews::new(directory.scope_catalog(), 0);
        for query in [
            Query::Nodes,
            Query::Providers,
            Query::Routes,
            Query::Completions,
            Query::Audit,
        ] {
            let mut scope = directory.scope_catalog()[0].clone();
            assert!(views.page(&scope, query, 0, 1).is_ok());
            scope.isolation_domain = "unknown".into();
            assert_eq!(views.page(&scope, query, 0, 1), Err(AccessError::Denied));
            scope.project_id.clear();
            assert_eq!(views.page(&scope, query, 0, 1), Err(AccessError::Denied));
        }
    }
}
