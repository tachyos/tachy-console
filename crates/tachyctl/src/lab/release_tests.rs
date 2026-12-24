use super::tests::{platform_sample, receipt, sample};
use super::*;
use serde_json::json;

fn with_phase(phase: &str) -> Value {
    let mut v = platform_sample();
    let producing = matches!(phase, "active" | "restored");
    let mut action = match phase {
        "probed" => "reprobe",
        "staged" => "stage",
        "published" => "publish",
        "failed" => "bad_canary",
        "active" => "activate",
        "restored" => "revert",
        _ => phase,
    };
    let mut target = "G2";
    let interrupted = phase == "interrupted";
    if interrupted {
        action = "fail";
        target = "N5";
    } else {
        v["nodes"][4]["state"] = json!(if producing { "ready" } else { "drained" });
        v["online_gpus"] = json!(64);
        v["pending_gpus"] = json!(0);
        v["groups"][1]["pending_gpus"] = json!(0);
        if producing {
            for n in &mut v["nodes"].as_array_mut().unwrap()[4..] {
                n["generation"] = json!(2);
            }
            v["groups"][1]["ready"] = json!(true);
            v["groups"][1]["state"] = json!("ready");
            v["groups"][1]["ready_members"] = json!(4);
            v["ready_groups"] = json!(2);
        } else {
            v["groups"][1]["state"] = json!("drained");
            v["nodes"][4]["generation"] = json!(1);
            v["groups"][1]["generation"] = json!(1);
        }
    }
    v["events"][0]["action"] = json!(action);
    v["events"][0]["target"] = json!(target);
    v["events"][0]["pending_gpus"] = v["pending_gpus"].clone();
    v["events"][0]["after_groups"] = v["ready_groups"].clone();
    let tested = producing || matches!(phase, "canary" | "failed");
    let artifact = !matches!(phase, "probed" | "interrupted");
    let profile = artifact && phase != "staged";
    let digest = |ok: bool| {
        if ok {
            format!("sha256:{}", "b".repeat(64))
        } else {
            String::new()
        }
    };
    v["rollout"] = json!({
        "group":"G2","members":[5,6,7,8],"phase":phase,"since":2,
        "cell":"C1","generation":v["groups"][1]["generation"],"manifest":"9".repeat(64),
        "artifact_digest":if artifact{release::SAMPLE}else{""},"profile_digest":digest(profile),
        "canary_cases":if tested {4}else{0},
        "outputs":if tested {json!([[1],[4,11,17],[10,11,14,if phase=="failed"{18}else{17}],[28,56,35,8,17]])} else {json!([])},
        "canary_passed":if phase=="failed" {3} else if tested {4} else {0},
        "variant":if phase=="restored"{"v1"}else{"v2"}
    });
    v
}

#[test]
fn platform_release_evidence_is_scoped_to_its_phase_and_group() {
    let q = Query::Snapshot("platform");
    for phase in [
        "probed",
        "staged",
        "published",
        "canary",
        "failed",
        "active",
        "interrupted",
        "restored",
    ] {
        let mut v = with_phase(phase);
        assert!(q.check(&v), "{phase}");
        v["rollout"]["unknown"] = json!("untrusted");
        assert!(!q.check(&v));
    }
    let mut tenant = sample();
    tenant["rollout"] = with_phase("canary")["rollout"].clone();
    assert!(!Query::Snapshot("alpha-one").check(&tenant));
    for (k, x) in [
        ("group", json!("G3")),
        ("cell", json!("C9")),
        ("generation", json!(1)),
        ("since", json!(3)),
        ("members", json!([4, 5, 6, 7])),
        ("phase", json!("bad")),
        ("manifest", json!("A".repeat(64))),
        ("variant", json!("v1")),
        ("profile_digest", json!("")),
        ("artifact_digest", json!("b".repeat(64))),
        (
            "artifact_digest",
            json!(format!("sha256:{}", "3".repeat(64))),
        ),
        ("canary_cases", json!(0)),
        ("canary_passed", json!(3)),
        (
            "outputs",
            json!([[1], [4, 11, 17], [10, 11, 14, 18], [28, 56, 35, 8, 17]]),
        ),
        ("outputs", json!([[1], [4, 11, 17], [], []])),
    ] {
        let mut v = with_phase("active");
        v["rollout"][k] = x;
        assert!(!q.check(&v), "{k}");
    }
    let mut v = with_phase("active");
    v["nodes"][6]["generation"] = json!(1);
    assert!(!q.check(&v));
    let mut v = with_phase("failed");
    v["rollout"]["canary_passed"] = json!(4);
    assert!(!q.check(&v));
    let mut v = with_phase("active");
    v["events"][0]["action"] = json!("publish");
    assert!(!q.check(&v));
    let mut v = with_phase("staged");
    v["groups"][1]["state"] = json!("ready");
    assert!(!q.check(&v));
    let mut v = with_phase("probed");
    v["rollout"]["artifact_digest"] = json!(format!("sha256:{}", "b".repeat(64)));
    assert!(!q.check(&v));
}

#[test]
fn release_receipts_accept_only_group_actions_on_the_observed_layout() {
    let q = Query::Receipt("lab-key.1");
    for a in [
        "reprobe",
        "stage",
        "publish",
        "canary",
        "bad_canary",
        "activate",
        "abort",
        "revert",
    ] {
        let mut v = receipt();
        v["receipt"]["action"] = json!(a);
        for bad in ["N1", "G3", "G10", "G01", "C1/G1", ""] {
            v["receipt"]["target"] = json!(bad);
            assert!(!q.check(&v), "{a} {bad}");
        }
        v["receipt"]["target"] = json!("G2");
        assert!(q.check(&v), "{a}");
        v["receipt"]["before_layout"] = json!("single8");
        v["receipt"]["after_layout"] = json!("single8");
        assert!(!q.check(&v));
        v["receipt"]["before_layout"] = json!("fleet16");
        v["receipt"]["after_layout"] = json!("fleet16");
        v["receipt"]["target"] = json!("G4");
        assert!(q.check(&v));
    }
}
