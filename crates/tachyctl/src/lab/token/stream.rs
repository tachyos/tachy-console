//! Reconstruct the speculative path from the original inputs. Never infer
//! an execution or the end of a hold from a reported aggregate.
use super::{INVALID_INPUT, Value, fields, json};
use std::io::Read;

fn valid(input: &Value) -> bool {
    let p = &input["token_stream"];
    fields(input, &["token_stream"])
        && fields(
            p,
            &["case gap_ms lead_ms net_kib_ms held_kib root_kib price_fen_gib"],
        )
        && matches!(
            p["case"].as_str(),
            Some("normal" | "gap" | "cancel" | "corrupt" | "rebound" | "late" | "cut")
        )
        && matches!(p["gap_ms"].as_u64(), Some(1..=120))
        && matches!(p["lead_ms"].as_u64(), Some(1..=160))
        && matches!(p["net_kib_ms"].as_u64(), Some(0..=4))
        && matches!(p["held_kib"].as_u64(), Some(0..=144))
        && matches!(p["root_kib"].as_u64(), Some(0..=384))
        && (p["price_fen_gib"].is_null() || matches!(p["price_fen_gib"].as_u64(), Some(0..=1000)))
}

pub(super) fn input(name: &str, stdin: impl Read) -> Result<Value, &'static str> {
    let value = if name == "-" {
        super::read_input(stdin)?
    } else {
        let case = if name == "demo" { "normal" } else { name };
        json!({"token_stream":{"case":case,"gap_ms":32,"lead_ms":80,"net_kib_ms":1,
            "held_kib":0,"root_kib":384,"price_fen_gib":12}})
    };
    valid(&value).then_some(value).ok_or(INVALID_INPUT)
}

// Since every grant consumes a full bucket, retained completions alone
// determine the two free preparation counts. Ignore report-supplied times.
fn path(p: &Value, retry: bool) -> Value {
    let value = |k: &str| p[k].as_u64().unwrap();
    let (rate, held) = (value("net_kib_ms"), value("held_kib"));
    let mut ends: Vec<(u64, usize)> = vec![];
    let mut now = 0;
    let mut last = None;
    let mut cut = None;
    let mut polls = 0;
    let mut checks = 0;
    let mut grants = 0;
    let mut starts = 0;
    let mut peak = held;
    let mut rows = vec![];
    for j in 0..8 {
        let at = j * value("gap_ms");
        let limit = at + value("lead_ms");
        now = now.max(at);
        let fault = if j == 0 {
            p["case"].as_str().unwrap()
        } else {
            "normal"
        };
        let head = now;
        let mut visits = vec![];
        let reason = loop {
            ends.retain(|&(end, _)| end > now);
            let balance = if cut.is_some_and(|x| now >= x) {
                0
            } else {
                value("root_kib") - grants * 48
            };
            let credit = if rate == 0 {
                0
            } else {
                last.map_or(48, |x: u64| ((now - x) * rate).min(48))
            };
            let room = 144 - held - 48 * ends.len() as u64;
            let why = match () {
                _ if now >= limit => "deadline",
                _ if fault == "gap" => "gap",
                _ if balance < 48 => "budget",
                _ if rate == 0 => "protected",
                _ if room < 48 => "space",
                _ if credit < 48 => "rate",
                _ => "ready",
            };
            checks += 1;
            visits.push(json!({"at_ms":now,"room_kib":room,"credit_kib":credit,"budget_kib":balance,"reason":why}));
            match why {
                "space" if retry && !ends.is_empty() => {
                    now = limit.min(ends.iter().min().unwrap().0)
                }
                "rate" if retry => now = limit.min(now + (48 - credit).div_ceil(rate)),
                _ => break why,
            }
            if let Some(stop) = cut {
                now = now.min(stop);
            }
        };
        polls += now - head + 1;
        let mut row =
            json!({"phase":j+1,"arrival_ms":at,"checks":visits,"outcome":reason,"handoff":null});
        if reason == "ready" {
            let mut best = u64::MAX;
            let mut group = 0;
            let mut rank_times = [0; 4];
            let mut full = 0;
            let mut adaptive = 0;
            let mut covered = false;
            for i in 0..2 {
                if ends.iter().filter(|(_, g)| *g == i).count() >= 2 {
                    continue;
                }
                let tails = if i == 0 {
                    [18, 16, 24, 52]
                } else {
                    [8, 8, 8, 10]
                };
                let times =
                    std::array::from_fn(|n| now + (12 * (n as u64 + 1)).div_ceil(rate) + tails[n]);
                let gate = limit + 12 * i as u64;
                let ready = gate.max(*times.iter().max().unwrap());
                if ready < best {
                    group = i;
                    best = ready;
                    rank_times = times;
                }
                full += 1;
                if !covered {
                    adaptive += 1;
                }
                covered |= ready == gate;
            }
            if fault == "cut" {
                cut = Some(best);
            }
            let outcome = match fault {
                _ if cut.is_some_and(|x| best >= x) => "cut",
                "corrupt" | "rebound" | "cancel" => fault,
                _ => "started",
            };
            let ok = outcome == "started";
            let end = best + if fault == "late" { 72 } else { 8 };
            let mut actual = rank_times.map(Some);
            if fault == "corrupt" {
                actual[3] = None;
            }
            grants += 1;
            starts += u64::from(ok);
            last = Some(now);
            ends.push((end, group));
            peak = peak.max(held + 48 * ends.len() as u64);
            row["outcome"] = json!(outcome);
            row["handoff"] = json!({
                "group":if group==0{"G1"}else{"G2"},"slot_ms":limit+12*group as u64,"admit_ms":now,
                "predicted_ms":best,"visible_ms":actual,"start_ms":ok.then_some(best),"release_ms":end,
                "e_groups":full,"f_groups":adaptive,"index_groups":adaptive,
                "guard_calls":u64::from(ok || outcome=="rebound"),"readers":if ok{12}else{0},
                "input_tokens":if ok{45}else{0},"tokens":if ok{vec![87,131,218]}else{vec![]},
                "copy_kib":48,"unread_kib":if ok{0}else{48}
            });
        }
        rows.push(row);
    }
    let end = ends.into_iter().map(|(t, _)| t).fold(now, u64::max);
    let price = |n: u64| {
        p["price_fen_gib"]
            .as_u64()
            .map(|v| (v * n * 48 * 10_000_000 + 524288) / 1048576)
    };
    let work = json!({"poll_checks":polls, "published_shards":64,
        "previews":grants + u64::from(p["case"]=="gap"),"full_plans":2*grants});
    json!({"rows":rows,"cut_ms":cut,"work":work,"totals":{"grants":grants,"checks":checks,
        "starts":starts,"deferred":8-grants,"charged_kib":48*grants,"copy_kib":48*grants,
        "unread_kib":48*(grants-starts),"input_tokens":45*starts,"output_tokens":3*starts,
        "readers":12*starts,"peak_held_kib":peak,"final_held_kib":held,"end_ms":end,
        "copy_nano":price(grants),"unread_nano":price(grants-starts)}})
}

pub(super) fn check(input: &Value, report: &Value) -> bool {
    let p = &input["token_stream"];
    valid(input)
        && *report
            == json!({"schema":"tachy.token.stream.v1","source":"host-stream","inputs":p,
        "synthetic":true,"execution_allowed":false,"resource_lease":false,
        "once":path(p,false),"queued":path(p,true)})
}

pub(super) fn display(r: &Value) {
    println!(
        "Local synthetic Host stream. Deferred work returns to the caller. No production delivery."
    );
    for name in ["once", "queued"] {
        let d = &r[name];
        let t = &d["totals"];
        println!(
            "{}  starts {} / 8  deferred {}  output {}  copied {} KiB  unread {} KiB  estimated copy cost {} nano-CNY",
            name,
            t["starts"],
            t["deferred"],
            t["output_tokens"],
            t["copy_kib"],
            t["unread_kib"],
            t["copy_nano"]
        );
        let w = &d["work"];
        println!(
            "  path checks {}  1 ms polling reference {}  shards published {}  previews {}  E+F plans {}",
            t["checks"], w["poll_checks"], w["published_shards"], w["previews"], w["full_plans"]
        );
        for row in d["rows"].as_array().unwrap() {
            let h = &row["handoff"];
            println!(
                "  {}: {}  {}  admission {}  start {}  release {} ms",
                row["phase"],
                row["outcome"].as_str().unwrap(),
                h["group"].as_str().unwrap_or("-"),
                h["admit_ms"],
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
    fn one_complete_named_bounded_request() {
        let v = input("demo", &[][..]).unwrap();
        let raw = v.to_string();
        let parse = |s: &str| input("-", s.as_bytes());
        assert_eq!(parse(&raw), Ok(v.clone()));
        assert_eq!(input("normal", &[][..]), Ok(v));
        assert!(parse(&raw.replace("\"case\":", "\"case\":\"cut\",\"case\":")).is_err());
        assert!(parse(&raw.replace("32", "-0")).is_err());
        assert!(parse(&raw.replace("384", "384.0")).is_err());
        assert!(parse(&raw.replace("384", "true")).is_err());
        assert!(parse(&raw.replace("normal", "execute")).is_err());
        assert!(parse(&raw.replace("12", "null")).is_ok());
        assert!(parse(&(" ".repeat(8192) + &raw)).is_err());
        assert!(input("/tmp/source", &[][..]).is_err());
    }

    #[test]
    fn recover_timing_cut_and_empty_price_from_the_inputs() {
        let v = input("demo", &[][..]).unwrap();
        let p = &v["token_stream"];
        let once = path(p, false);
        let queued = path(p, true);
        assert_eq!(once["totals"]["starts"], 4);
        assert_eq!(queued["totals"]["starts"], 7);
        assert_eq!(
            queued["work"],
            json!({"published_shards":64,"previews":7,"full_plans":14,"poll_checks":248})
        );
        assert_eq!(queued["rows"][5]["outcome"], "deadline");
        assert_eq!(queued["rows"][6]["handoff"]["admit_ms"], 240);
        let mut report = json!({"schema":"tachy.token.stream.v1","source":"host-stream","inputs":p,
            "synthetic":true,"execution_allowed":false,"resource_lease":false,"once":once,"queued":queued});
        assert!(check(&v, &report));
        report["queued"]["rows"][6]["handoff"]["admit_ms"] = json!(239);
        assert!(!check(&v, &report));
        let mut fault = p.clone();
        fault["case"] = json!("cut");
        fault["price_fen_gib"] = Value::Null;
        for mode in [false, true] {
            let r = path(&fault, mode);
            assert_eq!(r["cut_ms"], 92);
            if mode {
                assert_eq!(r["rows"][2]["checks"][1]["at_ms"], 92);
                assert_eq!(r["work"]["poll_checks"], 52);
            }
            assert_eq!(r["totals"]["unread_kib"], 96);
            assert!(r["totals"]["copy_nano"].is_null());
            assert_eq!(r["totals"]["starts"], 0);
        }
    }
}
