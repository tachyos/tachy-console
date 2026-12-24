//! Validate the optional platform-only deployment evidence before displaying it.
//! The response is still a synthetic observation, never an activation permit.
use super::{Value, fields};

pub(super) const SAMPLE: &str =
    "sha256:ec60cda5305c3c975fca0266faa85c1a329f72c6c3a2fab0f61c7814839b09cf";
const KEYS: &str = "group phase since cell generation members manifest
    artifact_digest profile_digest canary_cases canary_passed variant outputs";

fn group_index(layout: &Value, id: &Value) -> Option<usize> {
    match (layout.as_str()?, id.as_str()?) {
        ("dual4" | "split4" | "fleet16" | "single8", "G1") => Some(0),
        ("dual4" | "split4" | "fleet16", "G2") => Some(1),
        ("fleet16", "G3") => Some(2),
        ("fleet16", "G4") => Some(3),
        _ => None,
    }
}

pub(super) fn receipt(e: &Value) -> bool {
    e["before_layout"] == e["after_layout"]
        && group_index(&e["after_layout"], &e["target"]).is_some()
        && matches!(
            e["action"].as_str(),
            Some(
                "reprobe"
                    | "stage"
                    | "publish"
                    | "canary"
                    | "bad_canary"
                    | "activate"
                    | "abort"
                    | "revert"
            )
        )
}

fn hex(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn digest(value: &Value, required: bool) -> bool {
    if required {
        value
            .as_str()
            .and_then(|s| s.strip_prefix("sha256:"))
            .is_some_and(hex)
    } else {
        value == ""
    }
}

fn proof(r: &Value, phase: &str) -> bool {
    let (Some(total), Some(passed)) = (r["canary_cases"].as_u64(), r["canary_passed"].as_u64())
    else {
        return false;
    };
    let material = !matches!(phase, "probed" | "interrupted");
    r["manifest"].as_str().is_some_and(hex)
        && r["artifact_digest"] == if material { SAMPLE } else { "" }
        && digest(&r["profile_digest"], material && phase != "staged")
        && r["variant"] == if phase == "restored" { "v1" } else { "v2" }
        && match phase {
            "failed" => {
                total == 4
                    && passed == 3
                    && r["outputs"]
                        == serde_json::json!([
                            [1],
                            [4, 11, 17],
                            [10, 11, 14, 18],
                            [28, 56, 35, 8, 17]
                        ])
            }
            "canary" | "active" | "restored" => {
                total == 4
                    && total == passed
                    && r["outputs"]
                        == serde_json::json!([
                            [1],
                            [4, 11, 17],
                            [10, 11, 14, 17],
                            [28, 56, 35, 8, 17]
                        ])
            }
            "probed" | "staged" | "published" | "interrupted" => {
                total == 0 && passed == 0 && r["outputs"].as_array().is_some_and(Vec::is_empty)
            }
            _ => false,
        }
}

fn members(v: &Value, r: &Value, index: usize, phase: &str, since: u64) -> bool {
    let Some(g) = v["groups"].get(index) else {
        return false;
    };
    let Some(list) = r["members"].as_array() else {
        return false;
    };
    let width = if v["layout"] == "single8" { 8 } else { 4 };
    let cell = match v["layout"].as_str() {
        Some("split4") if index > 0 => "C2",
        Some("fleet16") if index > 1 => "C2",
        _ => "C1",
    };
    if r["cell"] != cell
        || !["cell", "members", "generation"]
            .iter()
            .all(|k| r[k] == g[k])
        || g["id"] != r["group"]
        || list.len() != width
    {
        return false;
    }
    let serving = matches!(phase, "active" | "restored");
    let mut max_epoch = 0;
    let mut drained = false;
    let mut lost = false;
    for (i, id) in list.iter().enumerate() {
        let j = index * width + i;
        let node = &v["nodes"][j];
        let Some(epoch) = node["generation"].as_u64() else {
            return false;
        };
        if *id != j + 1
            || node["node"] != *id
            || epoch == 0
            || epoch > v["revision"].as_u64().unwrap_or(0)
            || (serving && epoch != since)
        {
            return false;
        }
        max_epoch = max_epoch.max(epoch);
        match node["state"].as_str() {
            Some("ready") => {}
            Some("drained") => drained = true,
            Some("offline") => lost = true,
            _ => return false,
        }
    }
    g["generation"] == max_epoch
        && g["ready"] == serving
        && if serving {
            !drained && !lost && g["state"] == "ready" && g["pending_gpus"] == 0
        } else if lost {
            phase == "interrupted"
                && !drained
                && g["state"] == "fenced"
                && g["pending_gpus"] == width * 8
        } else {
            drained
                && g["state"] == "drained"
                && g["pending_gpus"] == 0
                && (phase == "interrupted" || max_epoch < since)
        }
}

// Bind a visible phase to its entry receipt, even if later tasks have run.
fn entry(v: &Value, r: &Value, phase: &str, since: u64, revision: u64) -> bool {
    if revision - since >= 50 {
        return true;
    }
    let e = &v["events"][(revision - since) as usize];
    if e["revision"] != since || e["after_layout"] != v["layout"] {
        return false;
    }
    if phase == "interrupted" {
        if e["action"] == "pkg_revoke" {
            return e["target"] == "window-1"
                && v["package"]["since"] == since
                && v["package"]["status"] == "revoked";
        }
        return matches!(e["action"].as_str(), Some("drain" | "fail"))
            && r["members"]
                .as_array()
                .is_some_and(|xs| xs.iter().any(|x| e["target"] == format!("N{x}")));
    }
    let expected = match phase {
        "probed" => "reprobe",
        "staged" => "stage",
        "published" => "publish",
        "failed" => "bad_canary",
        "canary" => "canary",
        "active" => "activate",
        "restored" => "revert",
        _ => return false,
    };
    e["target"] == r["group"] && e["action"] == expected
}

pub(super) fn valid(v: &Value, revision: u64) -> bool {
    let r = &v["rollout"];
    let (Some(phase), Some(since), Some(i)) = (
        r["phase"].as_str(),
        r["since"].as_u64(),
        group_index(&v["layout"], &r["group"]),
    ) else {
        return false;
    };
    fields(r, &[KEYS])
        && (2..=revision).contains(&since)
        && proof(r, phase)
        && members(v, r, i, phase, since)
        && (phase != "restored" || since == revision)
        && entry(v, r, phase, since, revision)
}
