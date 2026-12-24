//! Read-only projection of the fixed local model package. No raw bytes.
use super::{Value, fields};

const EXPECTED: &str = "a32f80f1091deaf482ea1c87da0b896c2a567a87226b2549141347acb0a0cf96";
const PART: &str = "3ce3967d1dc1ef0b46ea0a89cddbd2aa83e49a5e52c30863ae690946fc1541dd";
const BAD: &str = "740795f87f6899e3a8548cf64574aacb015d045bdb4cc6e8da9baad7eea0c9a4";
const EMPTY: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
const MODEL: &str = "sha256:ec60cda5305c3c975fca0266faa85c1a329f72c6c3a2fab0f61c7814839b09cf";

pub(super) fn receipt(event: &Value) -> bool {
    event["target"] == "window-1"
        && matches!(
            event["action"].as_str(),
            Some(
                "pkg_start"
                    | "pkg_resume"
                    | "pkg_fault"
                    | "pkg_verify"
                    | "pkg_publish"
                    | "pkg_cancel"
                    | "pkg_revoke"
                    | "pkg_purge"
            )
        )
}

pub(super) fn valid(v: &Value, revision: u64) -> bool {
    let Some(events) = v["events"].as_array() else {
        return false;
    };
    let anchor = events.iter().find(|e| receipt(e));
    let Some(p) = v.get("package") else {
        return anchor.is_none();
    };
    let (Some(since), Some(attempt), Some(status), Some(received), Some(actual)) = (
        p["since"].as_u64(),
        p["attempt"].as_u64(),
        p["status"].as_str(),
        p["received"].as_u64(),
        p["observed"].as_str(),
    ) else {
        return false;
    };
    if !fields(
        p,
        &[
            "status attempt since received total expected observed model_digest reference grant_epoch intact",
        ],
    ) || p["total"] != 410
        || p["model_digest"] != MODEL
        || p["expected"] != EXPECTED
        || !p["intact"].is_boolean()
        || !(2..=revision).contains(&since)
        || !(2..=since).contains(&attempt)
        || p["grant_epoch"]
            != if matches!(status, "revoked" | "purged") {
                2
            } else {
                1
            }
        || ((status == "paused") != (attempt == since))
        || p["reference"]
            != if status == "published" {
                format!("factory-lab/window-1@sha256:{EXPECTED}")
            } else {
                String::new()
            }
    {
        return false;
    }
    if let Some(r) = v.get("rollout") {
        match r["phase"].as_str() {
            Some("probed" | "restored") => {}
            Some("interrupted") if matches!(status, "published" | "revoked") => {}
            _ if status == "published" => {}
            _ => return false,
        }
    }
    let action = match (status, received, actual) {
        ("paused", 192, PART) => "pkg_start",
        ("quarantine", 410, EXPECTED) => "pkg_resume",
        ("quarantine", 410, BAD) => "pkg_fault",
        ("invalid", 410, BAD) | ("verified", 410, EXPECTED) => "pkg_verify",
        ("published", 410, EXPECTED) => "pkg_publish",
        ("cancelled", 0, EMPTY) => "pkg_cancel",
        ("revoked", 192, PART) | ("revoked", 410, EXPECTED | BAD) => "pkg_revoke",
        ("purged", 0, EMPTY) => "pkg_purge",
        _ => return false,
    };
    if revision - attempt < 50 {
        let start = &v["events"][(revision - attempt) as usize];
        if start["action"] != "pkg_start" || start["revision"] != attempt || !receipt(start) {
            return false;
        }
    }
    match anchor {
        Some(event) => event["action"] == action && event["revision"] == since,
        None => revision - since >= 50,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lab::{Query, tests::platform_sample};
    use serde_json::json;

    fn paused() -> Value {
        let mut v = platform_sample();
        v["events"][0]["action"] = json!("pkg_start");
        v["events"][0]["target"] = json!("window-1");
        v["package"] = json!({
            "status":"paused","attempt":2,"since":2,"received":192,"total":410,
            "expected":EXPECTED,"observed":PART,"model_digest":MODEL,
            "reference":"","grant_epoch":1,"intact":true
        });
        v
    }

    #[test]
    fn paused_requires_the_matching_entry_and_scope() {
        let q = Query::Snapshot("platform");
        let mut v = paused();
        assert!(q.check(&v));
        v["package"]["intact"] = json!(false);
        assert!(q.check(&v));
        v["events"][0]["target"] = json!("G1");
        assert!(!q.check(&v));
        v = paused();
        v.as_object_mut().unwrap().remove("package");
        assert!(!q.check(&v));
    }

    #[test]
    fn no_unverified_handle_or_embedded_bytes() {
        let q = Query::Snapshot("platform");
        for (field, value) in [
            ("status", json!("published")),
            ("reference", json!("unverified")),
            ("attempt", json!(1)),
            ("received", json!(410)),
            ("total", json!(420)),
            ("expected", json!(BAD)),
            ("observed", json!(EXPECTED)),
            ("data", json!([2, 3, 1])),
            ("grant_epoch", json!(2)),
            ("intact", json!(1)),
        ] {
            let mut v = paused();
            v["package"][field] = value;
            assert!(!q.check(&v), "{field}");
        }
    }
}
