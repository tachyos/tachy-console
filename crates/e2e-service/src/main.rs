#![forbid(unsafe_code)]
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::{SystemTime, UNIX_EPOCH};
const VALID_PLAN: &str = "tachy-infer:infer-plan:plan-001@v1#sha256=0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const VALID_BACKEND: &str = "tachy-infer:backend-variant:backend-001@v1#sha256=abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789";
fn json(status: &str, value: serde_json::Value) -> Vec<u8> {
    let body = value.to_string();
    format!("HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).into_bytes()
}
fn request(stream: &mut TcpStream) -> Option<(String, String)> {
    let mut b = Vec::new();
    let mut x = [0_u8; 4096];
    loop {
        let n = stream.read(&mut x).ok()?;
        if n == 0 {
            break;
        }
        b.extend_from_slice(&x[..n]);
        if b.windows(4).any(|w| w == b"\r\n\r\n") || b.len() > 32 * 1024 {
            break;
        }
    }
    let s = String::from_utf8(b).ok()?;
    let p = s.lines().next()?.split_whitespace().collect::<Vec<_>>();
    (p.len() >= 2).then(|| (p[0].to_owned(), p[1].to_owned()))
}
fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}
fn handle(component: &str, method: &str, path: &str) -> (String, serde_json::Value) {
    if method == "GET" && path == "/healthz" {
        return (
            "200 OK".into(),
            serde_json::json!({"ok":true,"component":component}),
        );
    }
    if method == "POST" && path == "/validate-invalid" {
        let rejected = tachy_contract_ref::ContractRef::parse_typed(
            "infer-plan:sha256:legacy",
            "tachy-infer",
            "infer-plan",
        )
        .is_err();
        return (
            if rejected {
                "422 Unprocessable Entity"
            } else {
                "500 Internal Server Error"
            }
            .into(),
            serde_json::json!({"ok":rejected,"component":component,"error":"invalid contract reference rejected"}),
        );
    }
    if method != "POST" || path != "/validate" {
        return (
            "404 Not Found".into(),
            serde_json::json!({"ok":false,"error":"not found"}),
        );
    }
    let refs_ok =
        tachy_contract_ref::ContractRef::parse_typed(VALID_PLAN, "tachy-infer", "infer-plan")
            .is_ok()
            && tachy_contract_ref::ContractRef::parse_typed(
                VALID_BACKEND,
                "tachy-infer",
                "backend-variant",
            )
            .is_ok();
    let component_ok = match component {
        "infer" => {
            tachy_infer_contracts::validate_inference_contract_refs(VALID_PLAN, VALID_BACKEND)
                .is_ok()
        }
        "loom" => loom_core::validate_inference_contract_refs(VALID_PLAN, VALID_BACKEND).is_ok(),
        "warp" => {
            warp_core::artifact::validate_inference_contract_refs(VALID_PLAN, VALID_BACKEND).is_ok()
        }
        "console" => {
            let d = tachy_console_contracts::PlanDraft {
                draft_id: "e2e-draft".into(),
                tenant_id: "tenant-a".into(),
                author: "operator".into(),
                instruction_refs: vec!["doc:e2e".into()],
                data_spec_refs: vec!["spec:e2e".into()],
                model_artifact_ref: "artifact:model-small".into(),
                target_nodes: vec!["m6-local".into()],
                requested_profile: "profile:e2e".into(),
                policy_revision: "policy-1".into(),
                idempotency_key: "e2e-idem".into(),
                expires_at_ms: now_ms() + 60_000,
            };
            tachy_console_api::compile_plan(&d, now_ms()).is_ok()
        }
        _ => false,
    };
    let object = tachy_kv_data_layer_adapter::DataObjectRef {
        tenant_id: "tenant-a".into(),
        namespace: "engine-7".into(),
        object_id: "kv-prefix-001".into(),
        model_revision: "model-small@v1".into(),
        layout_fingerprint: "layout-v1".into(),
        content_digest: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".into(),
        block_index: 3,
        key_hash: 0xfeed,
        object_epoch: 9,
        node_id: 4,
    };
    let lease = tachy_kv_data_layer_adapter::DataLease {
        lease_id: "lease-1".into(),
        tenant_id: "tenant-a".into(),
        namespace: "engine-7".into(),
        object_id: "kv-prefix-001".into(),
        model_revision: "model-small@v1".into(),
        session_id: "session-1".into(),
        fencing_epoch: 12,
        fencing_token_digest: "digest:fence-e2e".into(),
        run_epoch: 1,
        environment_epoch: 1,
        expires_at_ms: now_ms() + 60_000,
    };
    let identity = tachy_kv_data_layer_adapter::KvIdentity {
        engine_id: 7,
        model_id: 42,
        block_index: 3,
        key_hash: 0xfeed,
        epoch: 9,
        node_id: 4,
    };
    let mapping_ok =
        tachy_kv_data_layer_adapter::map_object(&object, &lease, &identity, now_ms()).is_ok();
    let ok = refs_ok && component_ok && mapping_ok;
    (
        if ok {
            "200 OK"
        } else {
            "422 Unprocessable Entity"
        }
        .into(),
        serde_json::json!({"ok":ok,"component":component,"inference_plan_ref":VALID_PLAN,"backend_variant_ref":VALID_BACKEND,"contract_gate":"shared-tachy-contract-ref","tachy_kv_mapping_gate":mapping_ok}),
    )
}
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let c = a.get(1).map(String::as_str).unwrap_or("console");
    let p = a.get(2).and_then(|v| v.parse().ok()).unwrap_or(4300);
    let l = TcpListener::bind(("127.0.0.1", p)).expect("bind localhost");
    eprintln!("tachy-e2e-service component={c} listen=127.0.0.1:{p}");
    for mut s in l.incoming().flatten() {
        if let Some((m, path)) = request(&mut s) {
            let r = handle(c, &m, &path);
            let _ = s.write_all(&json(&r.0, r.1));
        }
    }
}
