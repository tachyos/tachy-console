//! Recreate each wire and reader timeline using only the bounded request.
//! This verification clock is separate from the lab's event-driven runner.
use super::{INVALID_INPUT, Value, fields, json};
use std::io::Read;

fn valid(input: &Value) -> bool {
    let key = if input.get("token_expand").is_some() {
        "token_expand"
    } else {
        "token_batch"
    };
    let p = &input[key];
    fields(input, &[key])
        && fields(
            p,
            &["case gap_ms lead_ms wire_kib_ms held_kib root_kib target_ms"],
        )
        && matches!(
            p["case"].as_str(),
            Some("normal" | "late" | "cancel" | "corrupt" | "rebound")
        )
        && matches!(p["gap_ms"].as_u64(), Some(1..=120))
        && matches!(p["lead_ms"].as_u64(), Some(1..=160))
        && matches!(p["wire_kib_ms"].as_u64(), Some(1..=4))
        && matches!(p["held_kib"].as_u64(), Some(0..=112))
        && matches!(p["root_kib"].as_u64(), Some(0..=384))
        && matches!(p["target_ms"].as_u64(), Some(1..=1600))
}

pub(super) fn input(name: &str, stdin: impl Read) -> Result<Value, &'static str> {
    let v = if name == "-" {
        super::read_input(stdin)?
    } else {
        let key = if name == "expand" {
            "token_expand"
        } else {
            "token_batch"
        };
        let case = if matches!(name, "demo" | "expand") {
            "normal"
        } else {
            name
        };
        json!({(key):{"case":case,"gap_ms":32,"lead_ms":80,"wire_kib_ms":1,
            "held_kib":0,"root_kib":384,"target_ms":180}})
    };
    valid(&v).then_some(v).ok_or(INVALID_INPUT)
}

fn path(p: &Value, mode: &str, expand: bool) -> Value {
    let mut evaluated = 0;
    let num = |k: &str| p[k].as_u64().unwrap();
    let rate = num("wire_kib_ms");
    let mut remaining: Vec<u64> = (0..8).map(|j| j * num("gap_ms")).collect();
    let mut exits = Vec::<(u64, usize)>::new();
    let mut peak = num("held_kib");
    let mut charged = 0;
    let mut rows = vec![Value::Null; 8];
    let mut starts = vec![];
    let mut now = 0;
    while let Some(&first) = remaining.first() {
        now = now.max(first);
        let due = first + num("lead_ms");
        // One transmission consumes the entire wire. Scan only idle ticks
        // until a full 48 KiB fits, including the protected foreground slot.
        let used = exits.iter().filter(|(end, _)| *end > now).count() as u64;
        let held = num("held_kib") + 48 * used;
        let pick = if now >= due {
            (held <= 112).then_some(0)
        } else if held > 64 || charged + 48 > num("root_kib") {
            None
        } else {
            match mode {
                "queued" => Some(0),
                "once" => remaining.iter().position(|&a| a == now),
                _ => None,
            }
        };
        let Some(index) = pick else {
            now += 1;
            continue;
        };
        let a = remaining.remove(index);
        let j = (a / num("gap_ms")) as usize;
        let gate = a + num("lead_ms");
        let route = if now < gate {
            charged += 48;
            "prefetch"
        } else {
            "demand"
        };
        let wire_end = now + 48 / rate;
        peak = peak.max(held + 48);
        let mut candidates = vec![];
        for (i, tails) in [[18, 16, 24, 52], [8, 8, 8, 10]].into_iter().enumerate() {
            if exits
                .iter()
                .filter(|&&(end, g)| end > now && g == i)
                .count()
                >= 2
            {
                continue;
            }
            let mut visible = Vec::new();
            for (k, tail) in tails.into_iter().enumerate() {
                visible.push(now + 12 * (k as u64 + 1) / rate + tail);
            }
            candidates.push((visible.iter().copied().fold(gate, u64::max), i, visible));
        }
        let full = candidates.len();
        let work = if candidates[0].0 == gate { 1 } else { full };
        evaluated += work;
        let (start, g, visible) = candidates.into_iter().min().unwrap();
        let case = if j == 0 {
            p["case"].as_str().unwrap()
        } else {
            "normal"
        };
        let release = start + if case == "late" { 72 } else { 8 };
        exits.push((release, g));
        let ok = matches!(case, "normal" | "late");
        if ok {
            starts.push((start, start - a));
        }
        let mut visible = json!(visible);
        if case == "corrupt" {
            visible[3] = Value::Null;
        }
        rows[j] = json!({
            "phase":j+1,"arrival_ms":a,"gate_ms":gate,"route":route,"wire_end_ms":wire_end,
            "outcome":if ok{"started"}else{case},
            "handoff":{"admit_ms":now,"slot_ms":gate.max(now),"group":if g==0{"G1"}else{"G2"},
                "predicted_ms":start,"visible_ms":visible,"start_ms":ok.then_some(start),
                "release_ms":release,"e_groups":full,"f_groups":work,"index_groups":work,
                "guard_calls":u64::from(ok||case=="rebound"),"readers":12*u64::from(ok),
                "input_tokens":45*u64::from(ok),"tokens":if ok{vec![87,131,218]}else{vec![]},
                "copy_kib":48,"unread_kib":48*u64::from(!ok)}
        });
        now = wire_end;
    }
    let n = starts.len();
    let worst = starts.iter().map(|p| p.1).max().filter(|_| n == 8);
    let last = starts.iter().map(|p| p.0).max().filter(|_| n == 8);
    let mut report = json!({"rows":rows,"totals":{
        "starts":n,"prefetch":charged/48,"demand":8-charged/48,"charged_kib":charged,
        "met":starts.iter().filter(|p|p.1<=num("target_ms")).count(),
        "readers":12*n,"input_tokens":45*n,"output_tokens":3*n,"copy_kib":384,
        "unread_kib":48*(8-n),"worst_start_ms":worst,"last_start_ms":last,
        "wire_ms":384/rate,"peak_held_kib":peak,"final_held_kib":num("held_kib"),
        "end_ms":exits.iter().map(|x|x.0).max()
    }});
    if expand {
        report["work"] = json!({"groups":evaluated,"published_shards":64,"matched":8,
            "reference_shards":evaluated*4,"planned_shards":32});
    }
    report
}

fn expected(input: &Value) -> Value {
    let expand = input.get("token_expand").is_some();
    let p = &input[if expand {
        "token_expand"
    } else {
        "token_batch"
    }];
    json!({"schema":if expand{"tachy.token.expand.v1"}else{"tachy.token.batch.v1"},
        "source":if expand{"host-expand"}else{"host-batch"},"inputs":p,
        "synthetic":true,"execution_allowed":false,"resource_lease":false,
        "comparable":matches!(p["case"].as_str(),Some("normal"|"late")),
        "demand":path(p,"demand",expand),"once":path(p,"once",expand),"queued":path(p,"queued",expand)})
}

pub(super) fn check(input: &Value, r: &Value) -> bool {
    valid(input) && *r == expected(input)
}

pub(super) fn display(r: &Value) {
    println!(
        "Local synthetic batch. Shared serial wire. Target {} ms from arrival. No production delivery.",
        r["inputs"]["target_ms"]
    );
    if r["comparable"] != true {
        println!("Incomplete batch. No latency comparison.");
    }
    for mode in ["demand", "once", "queued"] {
        let t = &r[mode]["totals"];
        if let Some(w) = r[mode].get("work") {
            println!(
                "{}  {} shards published  {} groups checked  online shard estimates {} -> {}  {} / 8 decisions matched",
                mode,
                w["published_shards"],
                w["groups"],
                w["reference_shards"],
                w["planned_shards"],
                w["matched"]
            );
        }
        println!(
            "{}  starts {} / 8  target met {}  prefetch {}  demand {}  worst wait {} ms  drained {} ms",
            mode,
            t["starts"],
            t["met"],
            t["prefetch"],
            t["demand"],
            t["worst_start_ms"],
            t["end_ms"]
        );
        println!(
            "  wire {} ms  copy {} KiB  unread {} KiB  input {}  output {}",
            t["wire_ms"], t["copy_kib"], t["unread_kib"], t["input_tokens"], t["output_tokens"]
        );
        for row in r[mode]["rows"].as_array().unwrap() {
            let h = &row["handoff"];
            println!(
                "  {}  {}  {}  {}  sent {}..{}  start {}  release {} ms",
                row["phase"],
                row["route"].as_str().unwrap(),
                h["group"].as_str().unwrap(),
                row["outcome"].as_str().unwrap(),
                h["admit_ms"],
                row["wire_end_ms"],
                h["start_ms"],
                h["release_ms"]
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reject_extra_duplicate_and_invalid_numeric_values() {
        let v = input("demo", &[][..]).unwrap();
        let raw = v.to_string();
        let read = |s: &str| input("-", s.as_bytes());
        assert_eq!(read(&raw), Ok(v.clone()));
        for other in [
            raw.replace("384", "384.0"),
            raw.replace("32", "-0"),
            raw.replace("180", "true"),
            raw.replace("normal", "gap"),
            raw.replace("\"case\":", "\"case\":\"late\",\"case\":"),
            raw.replace("target_ms", "execute"),
            raw.replace("180", "1601"),
            " ".repeat(8192) + &raw,
        ] {
            assert!(read(&other).is_err());
        }
        assert!(input("cut", &[][..]).is_err());
    }

    #[test]
    fn distinct_inputs_bind_the_work_counts_and_the_shape() {
        let v = input("expand", &[][..]).unwrap();
        assert_eq!(
            v["token_expand"],
            input("demo", &[][..]).unwrap()["token_batch"]
        );
        let plain = json!({"token_batch":v["token_expand"]});
        let report = expected(&v);
        assert!(check(&v, &report));
        assert_eq!(report["queued"]["work"]["planned_shards"], 32);
        assert!(!check(&plain, &report));
        assert!(!check(&v, &expected(&plain)));
        let both = json!({"token_batch":v["token_expand"],"token_expand":v["token_expand"]});
        assert!(input("-", both.to_string().as_bytes()).is_err());
        for key in [
            "groups",
            "published_shards",
            "matched",
            "planned_shards",
            "reference_shards",
        ] {
            let mut other = report.clone();
            other["once"]["work"][key] = json!(0);
            assert!(!check(&v, &other));
        }
    }

    #[test]
    fn same_work_does_not_mean_faster_for_every_input() {
        for (name, ends) in [("demo", [482, 418, 402]), ("late", [482, 418, 426])] {
            let v = input(name, &[][..]).unwrap();
            let mut r = expected(&v);
            assert!(check(&v, &r));
            for (mode, end) in ["demand", "once", "queued"].into_iter().zip(ends) {
                assert_eq!(r[mode]["totals"]["end_ms"], end);
                assert_eq!(r[mode]["totals"]["copy_kib"], 384);
            }
            r["once"]["rows"][2]["handoff"]["tokens"][0] = json!(88);
            assert!(!check(&v, &r));
        }
        for name in ["corrupt", "cancel", "rebound"] {
            let v = input(name, &[][..]).unwrap();
            let mut r = expected(&v);
            assert!(check(&v, &r));
            assert!(r["once"]["totals"]["last_start_ms"].is_null());
            r["comparable"] = json!(true);
            assert!(!check(&v, &r));
        }
    }
}
