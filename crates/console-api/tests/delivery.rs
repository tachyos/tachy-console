//! CT-T09. Only the current, locally authorized session may receive a page.
use tachy_console_api::tenancy::{
    AccessError::*,
    Console, PrincipalType, Query, Reviewer, Session,
    delivery::{DeliveryKind::*, DeliveryRequest},
};

fn session(c: &Console, kind: PrincipalType, scope_index: usize, now: u64) -> Session {
    let mut s = c.session_for(kind, now).unwrap();
    let digest = c.scopes(&s, now).unwrap()[scope_index].digest().unwrap();
    c.select(&mut s, 0, &digest, now).unwrap();
    s
}
fn request(key: &str) -> DeliveryRequest<'_> {
    DeliveryRequest {
        kind: Export,
        generation: 1,
        query: Query::Providers,
        limit: 1,
        idempotency_key: key,
    }
}

#[test]
fn exports_are_scoped_minimal_and_replay_only_the_last_page() {
    let mut c = Console::synthetic(10);
    let s = session(&c, PrincipalType::Human, 0, 11);
    let req = request("a");
    let lease = c.open_delivery(&s, req, 12).unwrap();
    assert_eq!(c.open_delivery(&s, req, 13).unwrap(), lease);
    assert_eq!(lease.expires_at_ms, 10_012);
    for bad in [
        DeliveryRequest { limit: 0, ..req },
        DeliveryRequest { limit: 33, ..req },
        DeliveryRequest {
            idempotency_key: "",
            ..req
        },
        DeliveryRequest {
            idempotency_key: "x y",
            ..req
        },
    ] {
        assert!(c.open_delivery(&s, bad, 13).is_err());
    }
    for bad in [
        DeliveryRequest { limit: 2, ..req },
        DeliveryRequest {
            kind: Subscription,
            ..req
        },
        DeliveryRequest {
            query: Query::Completions,
            ..req
        },
        DeliveryRequest {
            generation: 2,
            ..req
        },
    ] {
        assert!(c.open_delivery(&s, bad, 14).is_err());
        assert!(c.deliver(&s, bad, &lease.cursor, 14).is_err());
    }
    assert!(c.renew_delivery(&s, req, &lease.cursor, 14).is_err());
    let first = c.deliver(&s, req, &lease.cursor, 15).unwrap();
    assert_eq!(&first.scope, s.active().unwrap());
    assert_eq!(
        (first.generation, first.query, first.kind),
        (1, Query::Providers, Export)
    );
    assert_eq!(first.rows.len(), 1);
    assert_eq!(first.rows[0].ordinal, 1);
    assert_eq!(first.rows[0].status, "unobserved");
    assert_eq!(first.observed_at_ms, 10);
    assert!(!first.execution_allowed);
    let serialized = serde_json::to_string(&first).unwrap();
    for secret in [
        "provider:",
        "cell-east",
        "m6-local",
        "human:",
        "tenant-b",
        "archive",
        "total",
        "digest",
        "object_id",
        "next_cursor",
        "session_token",
    ] {
        assert!(!serialized.contains(secret));
    }
    assert_eq!(c.deliver(&s, req, &lease.cursor, 16).unwrap(), first);
    assert!(c.open_delivery(&s, req, 16).is_err());
    let second = c
        .deliver(&s, req, first.next_cursor.as_deref().unwrap(), 17)
        .unwrap();
    assert_eq!(second.rows.len(), 1);
    assert_eq!(second.rows[0].ordinal, 2);
    assert!(second.next_cursor.is_none());
    assert!(c.deliver(&s, req, &lease.cursor, 17).is_err());
    assert_eq!(
        c.deliver(&s, req, first.next_cursor.as_deref().unwrap(), 18)
            .unwrap(),
        second
    );
    assert!(c.open_delivery(&s, req, 18).is_err());
}

#[test]
fn subscription_renewal_rotates_without_extending_through_retries() {
    let mut c = Console::synthetic(10);
    let s = session(&c, PrincipalType::Human, 0, 10);
    let req = DeliveryRequest {
        kind: Subscription,
        ..request("events")
    };
    let lease = c.open_delivery(&s, req, 10).unwrap();
    let first = c.deliver(&s, req, &lease.cursor, 11).unwrap();
    let pending = first.next_cursor.as_ref().unwrap();
    assert!(c.renew_delivery(&s, req, &lease.cursor, 12).is_err());
    let updated = c.renew_delivery(&s, req, pending, 9010).unwrap();
    assert_ne!(updated.cursor, *pending);
    assert_eq!(updated.expires_at_ms, 19010);
    assert_eq!(c.renew_delivery(&s, req, pending, 9011).unwrap(), updated);
    assert!(c.open_delivery(&s, req, 9011).is_err());
    for old in [pending, &lease.cursor] {
        assert!(c.deliver(&s, req, old, 9011).is_err());
    }
    assert!(c.renew_delivery(&s, req, pending, 10010).is_err());
    let again = c.renew_delivery(&s, req, &updated.cursor, 18010).unwrap();
    let final_lease = c.renew_delivery(&s, req, &again.cursor, 27010).unwrap();
    assert_eq!(final_lease.expires_at_ms, 30010);
    assert!(
        c.renew_delivery(&s, req, &final_lease.cursor, 28010)
            .is_err()
    );
    let page = c.deliver(&s, req, &final_lease.cursor, 30009).unwrap();
    assert_eq!(page.rows[0].ordinal, 2);
    assert!(page.next_cursor.is_none());
    assert!(
        c.renew_delivery(&s, req, &final_lease.cursor, 30009)
            .is_err()
    );
    assert!(c.deliver(&s, req, &final_lease.cursor, 30010).is_err());
    assert!(c.deliver(&s, req, &final_lease.cursor, 30009).is_err());
    assert!(c.open_delivery(&s, req, 30011).is_err());
}

#[test]
fn views_do_not_implicitly_allow_export_or_subscription() {
    let mut c = Console::synthetic(10);
    let mut service = session(&c, PrincipalType::Service, 0, 10);
    let mut model = session(&c, PrincipalType::ModelAgent, 0, 10);
    let mut human = session(&c, PrincipalType::Human, 0, 10);
    let mut reviewer = c.reviewer_session(Reviewer::First, 10).unwrap();
    c.select(
        &mut reviewer,
        0,
        &human.active().unwrap().digest().unwrap(),
        10,
    )
    .unwrap();
    for (s, q) in [
        (&mut service, Query::Providers),
        (&mut model, Query::Overview),
        (&mut human, Query::Nodes),
    ] {
        assert!(c.query(s, 1, q, 1, None, 10).is_ok());
        for kind in [Subscription, Export] {
            assert_eq!(
                c.open_delivery(
                    s,
                    DeliveryRequest {
                        kind,
                        query: q,
                        ..request("absent")
                    },
                    10
                ),
                Err(Denied)
            );
        }
    }
    let req = DeliveryRequest {
        kind: Subscription,
        query: Query::Completions,
        ..request("events")
    };
    assert_eq!(c.open_delivery(&reviewer, req, 10), Err(Denied));
    assert_eq!(
        c.open_delivery(
            &service,
            DeliveryRequest {
                kind: Export,
                ..req
            },
            10
        ),
        Err(Denied)
    );
    let t = c.open_delivery(&service, req, 300_005).unwrap();
    assert_eq!(t.expires_at_ms, service.expires_at_ms());
    assert!(c.renew_delivery(&service, req, &t.cursor, 300_006).is_err());
    let page = c.deliver(&service, req, &t.cursor, 300_009).unwrap();
    assert_eq!(page.rows[0].status, "unverified");
    assert!(c.deliver(&service, req, &t.cursor, 300_010).is_err());
}

#[test]
fn stale_sessions_and_cross_project_cursors_never_read_or_renew() {
    let mut c = Console::synthetic(10);
    let mut s = session(&c, PrincipalType::Human, 0, 10);
    let same = session(&c, PrincipalType::Human, 0, 10);
    let other = session(&c, PrincipalType::Human, 2, 10);
    let separate = Console::synthetic(10);
    let invalid = session(&separate, PrincipalType::Human, 0, 10);
    let req = DeliveryRequest {
        kind: Subscription,
        ..request("same-name")
    };
    let a = c.open_delivery(&s, req, 10).unwrap();
    for foreign in [&same, &other, &invalid] {
        assert_eq!(c.deliver(foreign, req, &a.cursor, 11), Err(Denied));
        assert_eq!(c.renew_delivery(foreign, req, &a.cursor, 11), Err(Denied));
    }
    assert!(c.open_delivery(&same, req, 11).is_err());
    let b = c.open_delivery(&other, req, 11).unwrap();
    assert_ne!(b.cursor, a.cursor);
    assert_eq!(c.deliver(&other, req, &a.cursor, 11), Err(Denied));
    let only = c.deliver(&other, req, &b.cursor, 11).unwrap();
    assert!(only.next_cursor.is_none());
    assert_eq!(&only.scope, other.active().unwrap());
    for index in [1, 0] {
        let current = s.generation();
        let scope = c.scopes(&s, 12).unwrap()[index].digest().unwrap();
        let generation = c.select(&mut s, current, &scope, 12).unwrap();
        for attempt in [req, DeliveryRequest { generation, ..req }] {
            assert_eq!(c.deliver(&s, attempt, &a.cursor, 12), Err(Denied));
            assert_eq!(c.renew_delivery(&s, attempt, &a.cursor, 12), Err(Denied));
        }
        if index == 1 {
            assert!(
                c.open_delivery(
                    &s,
                    DeliveryRequest {
                        generation,
                        kind: Export,
                        ..request("archive")
                    },
                    12
                )
                .is_err()
            );
            assert!(
                c.open_delivery(
                    &s,
                    DeliveryRequest {
                        generation,
                        idempotency_key: "archive",
                        ..req
                    },
                    12
                )
                .is_ok()
            );
        }
    }
    assert!(
        c.open_delivery(
            &s,
            DeliveryRequest {
                generation: 3,
                ..req
            },
            12
        )
        .is_err()
    );
    let fresh = DeliveryRequest {
        generation: 3,
        idempotency_key: "fresh",
        ..req
    };
    assert!(c.open_delivery(&s, fresh, 12).is_ok());
}

#[test]
fn revocation_or_retirement_blocks_page_replay_and_every_continuation() {
    for policy in [false, true] {
        for kind in [Export, Subscription] {
            let mut c = Console::synthetic(10);
            let s = session(&c, PrincipalType::Human, 0, 10);
            let req = DeliveryRequest {
                kind,
                ..request("open")
            };
            let initial = c.open_delivery(&s, req, 10).unwrap();
            let first = c.deliver(&s, req, &initial.cursor, 11).unwrap();
            let next = first.next_cursor.unwrap();
            if policy {
                c.retire_policy_revision("policy-17").unwrap()
            } else {
                c.revoke(PrincipalType::Human)
            }
            for cursor in [&initial.cursor, &next] {
                assert_eq!(c.deliver(&s, req, cursor, 12), Err(Denied));
                assert_eq!(c.renew_delivery(&s, req, cursor, 12), Err(Denied));
            }
            assert_eq!(c.open_delivery(&s, req, 12), Err(Denied));
            assert_eq!(
                c.open_delivery(
                    &s,
                    DeliveryRequest {
                        idempotency_key: "fresh",
                        ..req
                    },
                    12
                ),
                Err(Denied)
            );
        }
    }
    for role in [PrincipalType::Human, PrincipalType::Service] {
        let mut c = Console::synthetic(10);
        let s = session(&c, PrincipalType::Service, 0, 10);
        let req = DeliveryRequest {
            kind: Subscription,
            query: Query::Completions,
            ..request("delegated")
        };
        let old = c.open_delivery(&s, req, 10).unwrap();
        let renewed = c.renew_delivery(&s, req, &old.cursor, 11).unwrap();
        c.revoke(role);
        for token in [&old.cursor, &renewed.cursor] {
            assert_eq!(c.deliver(&s, req, token, 12), Err(Denied));
            assert_eq!(c.renew_delivery(&s, req, token, 12), Err(Denied));
        }
    }
}

#[test]
fn bounded_jobs_cannot_be_reissued_on_expiry_or_cross_tenant_capacity() {
    let mut c = Console::synthetic(10);
    let s = session(&c, PrincipalType::Human, 0, 10);
    let mut leases = Vec::new();
    for key in ["a", "b", "c", "d"] {
        let lease = c.open_delivery(&s, request(key), 11).unwrap();
        leases.push(lease);
    }
    assert_eq!(c.open_delivery(&s, request("e"), 11), Err(Capacity));
    assert_eq!(c.open_delivery(&s, request("a"), 11).unwrap(), leases[0]);
    // Quotas survive a fresh session for the same principal and scope.
    let same = session(&c, PrincipalType::Human, 0, 11);
    assert_eq!(c.open_delivery(&same, request("e"), 11), Err(Capacity));
    let other = session(&c, PrincipalType::Human, 2, 11);
    assert!(c.open_delivery(&other, request("e"), 11).is_ok());
    let sub = DeliveryRequest {
        kind: Subscription,
        ..request("f")
    };
    assert!(c.open_delivery(&s, sub, 11).is_ok());
    let first = c.deliver(&s, request("a"), &leases[0].cursor, 12).unwrap();
    for _ in 0..6 {
        assert_eq!(
            c.deliver(&s, request("a"), &leases[0].cursor, 12).unwrap(),
            first
        );
    }
    assert_eq!(c.open_delivery(&s, request("e"), 12), Err(Capacity));
    assert_eq!(
        c.renew_delivery(&s, sub, &leases[0].cursor, 13),
        Err(Denied)
    );
    assert_eq!(
        c.deliver(&s, request("b"), &leases[0].cursor, 13),
        Err(Denied)
    );
    let expires = leases[0].expires_at_ms;
    assert_eq!(
        c.deliver(
            &s,
            request("a"),
            first.next_cursor.as_deref().unwrap(),
            expires
        ),
        Err(Denied)
    );
    assert_eq!(
        c.deliver(&s, request("a"), &leases[0].cursor, expires - 1),
        Err(Denied)
    );
    assert_eq!(c.open_delivery(&s, request("a"), expires + 1), Err(Denied));
    for n in 4..32 {
        let key = format!("ready-{n}");
        let req = DeliveryRequest {
            limit: 2,
            ..request(&key)
        };
        let lease = c.open_delivery(&s, req, expires + 1).unwrap();
        let page = c.deliver(&s, req, &lease.cursor, expires + 1).unwrap();
        assert!(page.next_cursor.is_none());
        assert_eq!(page.rows.len(), 2);
    }
    assert_eq!(
        c.open_delivery(&s, request("g"), expires + 1),
        Err(Capacity)
    );
    assert_eq!(c.open_delivery(&s, request("a"), expires + 1), Err(Denied));
}

#[test]
fn guessed_or_wrong_mode_tokens_cannot_replace_a_delivery_cursor() {
    let mut c = Console::synthetic(10);
    let mut s = session(&c, PrincipalType::Human, 0, 10);
    let read = c
        .query(&mut s, 1, Query::Providers, 1, None, 11)
        .unwrap()
        .next_cursor
        .unwrap();
    let req = request("a");
    let a = c.open_delivery(&s, req, 11).unwrap();
    let sub = DeliveryRequest {
        kind: Subscription,
        ..request("b")
    };
    let b = c.open_delivery(&s, sub, 11).unwrap();
    let mut bad = a.cursor.clone();
    bad.replace_range(..1, if &a.cursor[..1] == "0" { "1" } else { "0" });
    for token in [&read, &b.cursor, &bad, "", &"9".repeat(65)] {
        assert_eq!(c.deliver(&s, req, token, 12), Err(Denied));
    }
    assert_eq!(c.renew_delivery(&s, sub, &a.cursor, 12), Err(Denied));
    assert!(
        c.query(&mut s, 1, Query::Providers, 1, Some(&a.cursor), 12)
            .is_err()
    );
    assert!(
        c.query(&mut s, 1, Query::Providers, 1, Some(&read), 12)
            .is_ok()
    );
    assert!(!format!("{a:?}").contains(&a.cursor));
    let page = c.deliver(&s, req, &a.cursor, 12).unwrap();
    assert!(!format!("{page:?}").contains(page.next_cursor.as_ref().unwrap()));
    assert_eq!(c.deliver(&s, sub, &b.cursor, 11), Err(Denied));
    assert_eq!(c.renew_delivery(&s, sub, &b.cursor, 11), Err(Denied));
    assert!(c.deliver(&s, sub, &b.cursor, 12).is_ok());
}

#[test]
fn cannot_backdate_creation_before_scope_selection_or_resurrect_an_old_renewal() {
    let mut c = Console::synthetic(10);
    let mut s = c.session_for(PrincipalType::Human, 10).unwrap();
    let key = c.scopes(&s, 10).unwrap()[0].digest().unwrap();
    c.select(&mut s, 0, &key, 100).unwrap();
    let req = DeliveryRequest {
        kind: Subscription,
        ..request("initial")
    };
    assert_eq!(c.open_delivery(&s, req, 99), Err(Denied));
    let lease = c.open_delivery(&s, req, 100).unwrap();
    assert_eq!(c.renew_delivery(&s, req, &lease.cursor, 100), Err(Denied));
    let updated = c.renew_delivery(&s, req, &lease.cursor, 101).unwrap();
    assert_eq!(c.open_delivery(&s, req, 101), Err(Denied));
    assert_eq!(
        c.renew_delivery(&s, req, &lease.cursor, 102).unwrap(),
        updated
    );
    let page = c.deliver(&s, req, &updated.cursor, 103).unwrap();
    assert!(page.next_cursor.is_some());
    assert_eq!(c.renew_delivery(&s, req, &lease.cursor, 103), Err(Denied));
    assert_eq!(c.deliver(&s, req, &lease.cursor, 104), Err(Denied));
    assert_eq!(c.deliver(&s, req, &updated.cursor, 104).unwrap(), page);
}

#[test]
fn distinct_principals_and_sources_have_no_shared_lease_or_raw_fields() {
    let mut c = Console::synthetic(10);
    let human = session(&c, PrincipalType::Human, 0, 10);
    let service = session(&c, PrincipalType::Service, 0, 10);
    let req = DeliveryRequest {
        kind: Subscription,
        query: Query::Completions,
        ..request("same")
    };
    let a = c.open_delivery(&human, req, 11).unwrap();
    let b = c.open_delivery(&service, req, 11).unwrap();
    assert_ne!(a.cursor, b.cursor);
    for (s, own, other) in [(&human, &a, &b), (&service, &b, &a)] {
        assert_eq!(c.deliver(s, req, &other.cursor, 12), Err(Denied));
        assert_eq!(c.renew_delivery(s, req, &other.cursor, 12), Err(Denied));
        let page = c.deliver(s, req, &own.cursor, 12).unwrap();
        assert_eq!(page.rows[0].status, "unverified");
        assert!(page.next_cursor.is_none());
    }
    let audit = DeliveryRequest {
        query: Query::Audit,
        ..request("audit")
    };
    let lease = c.open_delivery(&human, audit, 12).unwrap();
    let page = c.deliver(&human, audit, &lease.cursor, 13).unwrap();
    assert_eq!(page.rows[0].status, "synthetic");
    assert!(
        !serde_json::to_string(&page)
            .unwrap()
            .contains("audit:example")
    );
}
