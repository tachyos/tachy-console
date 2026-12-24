//! Compact, read-only Web projection. Never forward raw labels or device data.
use serde::{Deserialize, Serialize};
use serde_json::Value;

const INVALID: &str = "invalid Console management status";

pub(super) fn status(port: u16) -> Result<Value, String> {
    let value = super::send_json("127.0.0.1", port, "/api/management/status", None, None)?;
    checked(value).map_err(String::from)
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Status {
    schema: String,
    mode: String,
    configuration: String,
    execution_allowed: bool,
    summary: Option<Summary>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Summary {
    generation: u64,
    hosts: u32,
    nodev: u32,
    kvbox: u32,
    gpus: u32,
    visible_gpus: u32,
    instances: u32,
    observed_instances: u32,
    aggregate: String,
    output_tps: Option<f64>,
}

impl Summary {
    fn valid(&self) -> bool {
        if !(1..=9_007_199_254_740_991).contains(&self.generation)
            || !(1..=64).contains(&self.hosts)
            || self.nodev.checked_add(self.kvbox) != Some(self.hosts)
            || !(self.nodev..=self.nodev * 256).contains(&self.gpus)
            || self.instances > 128
            || self.instances > self.gpus
            || self.observed_instances > self.instances
        {
            return false;
        }
        // Device observations may differ from the requested inventory.
        match self.aggregate.as_str() {
            "no_instances" => self.instances == 0 && self.output_tps.is_none(),
            "incomplete" => self.observed_instances < self.instances && self.output_tps.is_none(),
            "current" | "mixed_models" | "unaligned" | "over_limit" => {
                self.instances > 0
                    && self.observed_instances == self.instances
                    && if self.aggregate == "current" {
                        self.output_tps.is_some_and(|v| v.is_finite() && v >= 0.0)
                    } else {
                        self.output_tps.is_none()
                    }
            }
            _ => false,
        }
    }
}

fn checked(value: Value) -> Result<Value, &'static str> {
    if value.get("summary").is_none()
        || (value["summary"].is_object() && value["summary"].get("output_tps").is_none())
    {
        return Err(INVALID);
    }
    let status: Status = serde_json::from_value(value).map_err(|_| INVALID)?;
    if status.schema != "tachy.console.status.v1"
        || status.mode != "management"
        || status.execution_allowed
        || !match status.configuration.as_str() {
            "configured" => status.summary.as_ref().is_some_and(Summary::valid),
            "unconfigured" | "invalid" | "changing" | "conflict" => status.summary.is_none(),
            _ => false,
        }
    {
        return Err(INVALID);
    }
    serde_json::to_value(status).map_err(|_| INVALID)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn compact_status_keeps_inventory_and_observations_separate() {
        let mut v = json!({"schema":"tachy.console.status.v1","mode":"management",
                          "configuration":"unconfigured","summary":null,"execution_allowed":false});
        assert_eq!(checked(v.clone()).unwrap(), v);
        v["configuration"] = json!("configured");
        assert!(checked(v.clone()).is_err());
        v["summary"] = json!({"generation":1,"hosts":6,"nodev":4,"kvbox":2,"gpus":32,
            "visible_gpus":0,"instances":0,"observed_instances":0,"aggregate":"no_instances","output_tps":null});
        assert_eq!(checked(v.clone()).unwrap(), v);
        for (k, x) in [
            ("hosts", json!(10)),
            ("nodev", json!(u32::MAX)),
            ("aggregate", json!("untrusted")),
            ("output_tps", json!(0)),
            ("observed_instances", json!(1)),
            ("nested", json!({"secret":"x"})),
        ] {
            let mut other = v.clone();
            other["summary"][k] = x;
            assert_eq!(checked(other), Err(INVALID));
        }
        v["summary"]["instances"] = json!(1);
        v["summary"]["observed_instances"] = json!(1);
        v["summary"]["aggregate"] = json!("current");
        assert!(checked(v.clone()).is_err());
        v["summary"]["output_tps"] = json!(120.0);
        assert_eq!(checked(v.clone()).unwrap(), v);
        v["mode"] = json!("demo");
        assert!(checked(v).is_err());
    }

    #[test]
    fn management_rejects_other_roles_and_unrelated_options() {
        for cmd in [
            "management status --session-file missing",
            "management status --cursor c",
            "management status --body-file missing",
            "management apply",
            "management status extra",
            "--url http://127.0.0.1:7311 management status",
        ] {
            let err =
                super::super::run(cmd.split_whitespace().map(String::from).collect()).unwrap_err();
            assert!(err.starts_with("expected"), "{cmd}");
        }
    }
}
