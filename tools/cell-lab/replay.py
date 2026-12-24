#!/usr/bin/env python3
"""Rebuild the frozen local cases from committed siblings in a new directory."""
import argparse
import hashlib
import io
import json
import os
from pathlib import Path
import re
import subprocess
import tarfile

CONSOLE = Path(__file__).resolve().parents[2]
SIBLINGS = CONSOLE.parent
SOURCES = ("loom-orchestrator", "warp-runtime", "tachy-infer",
           "tachy-exec", "tachy-connector", "tachy-common")
LOCAL = {"loom-core", "warp-core", "tachy-contract-ref", "tachy-infer-contracts",
         "tachy-exec", "tachy-connector-core", "tachy-cell-lab"}
FROZEN = {"cell-protocol.txt", "cell-cases.json", "gravity-protocol.txt",
          "gravity-cases.json", "reports.txt", "Cargo.lock"}
WINDOW = {"window-protocol.txt", "window-cases.json"}
READ = {"read-protocol.txt", "read-cases.json"}
READY = {"ready-protocol.txt", "ready-cases.json"}
BARRIER = {"barrier-protocol.txt"}
STREAM = {"stream-cases.json", "stream-protocol.txt"}
BATCH = {"batch-cases.json", "batch-protocol.txt"}
EXPAND = {"expand-cases.json", "expand-protocol.txt"}
REVIEW = {"expand-review.json"}
PREPARE = {"prepare-cases.json", "prepare-protocol.txt", "windows.json"}
WORK = {"work-cases.json", "work-protocol.txt"}
LIMIT = {"limit-case.json", "limit-protocol.txt"}


def require(ok, reason):
    if not ok:
        raise SystemExit(reason)


def git(repo, *args):
    return subprocess.check_output(["git", "-C", repo, *args])


def export(repo, revision, directory, *paths):
    require(re.fullmatch(r"[a-f0-9]{40}", revision), f"Invalid commit for {repo.name}")
    commit = git(repo, "rev-parse", "--verify", revision + "^{commit}").decode().strip()
    require(commit == revision, f"Commit mismatch for {repo.name}")
    directory.mkdir()
    data = git(repo, "archive", "--format=tar", revision, "--", *paths)
    with tarfile.open(mode="r:", fileobj=io.BytesIO(data)) as archive:
        for item in archive:
            path = Path(item.name)
            require(not path.is_absolute() and ".." not in path.parts, "Invalid archive path")
            dest = directory / path
            if item.isdir():
                dest.mkdir(parents=True, exist_ok=True)
            else:
                require(item.isfile(), f"Unexpected archive member {path}")
                dest.parent.mkdir(parents=True, exist_ok=True)
                with archive.extractfile(item) as src, dest.open("xb") as out:
                    out.write(src.read())
                dest.chmod(0o755 if item.mode & 0o111 else 0o644)
    print(f"{repo.name} {commit}", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, required=True, help="new directory outside source trees")
    parser.add_argument("--console", help="full trusted Console commit, default HEAD")
    args = parser.parse_args()
    revision = args.console or git(CONSOLE, "rev-parse", "HEAD").decode().strip()
    root = args.out.resolve()
    repos = [CONSOLE, *(SIBLINGS / n for n in SOURCES)]
    require(all(not root.is_relative_to(r.resolve()) for r in repos), "Choose an external output directory")
    require(not root.exists(), "Select a new directory")
    root.mkdir(mode=0o700, parents=True)
    family = root / "family"
    family.mkdir()
    console = family / "tachy-console"
    export(CONSOLE, revision, console, "tools/cell-lab")
    lab = console / "tools/cell-lab"
    pinned = json.loads((lab / "inputs.json").read_text(encoding="utf-8"))
    require(pinned["schema"] == "tachy.cell.replay.v1" and set(pinned["commits"]) == set(SOURCES),
            "Unexpected replay configuration")
    # Select extensions by the pinned revision, so the first two releases
    # can still be checked by the same driver.
    has_window = "window_freeze" in pinned
    has_read = "read_freeze" in pinned
    has_ready = "ready_freeze" in pinned
    require(has_ready == ("barrier_freeze" in pinned), "Incomplete readiness replay")
    has_limit = "limit_freeze" in pinned
    require(not has_limit or has_ready, "Missing original readiness protocol")
    has_stream = "stream_freeze" in pinned
    require(not has_stream or has_limit, "Missing prior limit samples")
    has_work = "work_freeze" in pinned
    require(not has_work or has_stream, "Missing original stream cases")
    has_batch = "batch_freeze" in pinned
    require(not has_batch or has_work, "Missing stream work cases")
    has_expand = "expand_freeze" in pinned
    require(not has_expand or has_batch, "Missing reference batch")
    require(has_expand == ("expand_review" in pinned), "Missing reviewed counts")
    has_prepare = "prepare_freeze" in pinned
    require(not has_prepare or has_expand, "Missing earlier expansion controls")
    required = FROZEN.copy()
    for key, files in (("window_freeze", WINDOW), ("read_freeze", READ),
                       ("ready_freeze", READY), ("barrier_freeze", BARRIER),
                       ("limit_freeze", LIMIT), ("stream_freeze", STREAM),
                       ("work_freeze", WORK), ("batch_freeze", BATCH),
                       ("expand_freeze", EXPAND), ("expand_review", REVIEW),
                       ("prepare_freeze", PREPARE)):
        require(all((lab / f).is_file() == (key in pinned) for f in files), f"Inconsistent {key}")
        if key in pinned:
            require(re.fullmatch(r"[a-f0-9]{40}", pinned[key]), f"Invalid {key}")
            required.update(files)
            if key not in ("window_freeze", "read_freeze"):
                for name in files:
                    original = git(CONSOLE, "show", pinned[key] + ":tools/cell-lab/" + name)
                    require(original == (lab / name).read_bytes(), f"Changed frozen sample {name}")
    require(set(pinned["sha256"]) == required, "Unexpected sample set")
    for path, digest in pinned["sha256"].items():
        require(hashlib.sha256((lab / path).read_bytes()).hexdigest() == digest, f"Changed {path}")
    for name in SOURCES:
        export(SIBLINGS / name, pinned["commits"][name], family / name)
    heads = {**pinned["commits"], "tachy-console": revision}
    (root / "heads.json").write_text(json.dumps(heads, indent=2) + "\n", encoding="utf-8")
    env = dict(os.environ, CARGO_TARGET_DIR=str(root / "target"), CARGO_NET_OFFLINE="true")
    flags = ["--locked", "--offline"]
    metadata = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--format-version", "1", *flags], cwd=lab, env=env))
    local = [p for p in metadata["packages"] if p["source"] is None]
    require(len(local) == len(LOCAL) and {p["name"] for p in local} == LOCAL
            and all(Path(p["manifest_path"]).resolve().is_relative_to(family) for p in local),
            "Unexpected local dependencies")
    for command in [["test", "--release", *flags], ["build", "--release", *flags]]:
        subprocess.run(["cargo", *command], check=True, cwd=lab, env=env)
    binary = root / "target/release/tachy-cell-lab"
    reference = json.loads((lab / "cell-cases.json").read_text(encoding="utf-8"))
    cases = reference["expect"]
    require(len(cases) == 11 and all(re.fullmatch("[a-z_]+", c) for c in cases),
            "Unexpected process cases")
    if has_read:
        extra = json.loads((lab / "read-cases.json").read_text(encoding="utf-8"))["expect"]
        require(set(extra) == {"corrupt", "rebound"} and not extra.keys() & cases.keys(),
                "Unexpected read cases")
        cases.update(extra)
    samples = {}
    for name in (["gravity", "window"] if has_window else ["gravity"]):
        samples[name] = json.loads((lab / f"{name}-cases.json").read_text(encoding="utf-8"))["input"]
    require(not samples.keys() & cases.keys(), "Conflicting report names")
    samples.update({case: {"token_cell": case} for case in cases})
    paired = {}
    if has_ready:
        ready = json.loads((lab / "ready-cases.json").read_text(encoding="utf-8"))
        require(len(ready["expect"]) == 12, "Unexpected readiness cases")
        if has_limit:
            cap = json.loads((lab / "limit-case.json").read_text(encoding="utf-8"))
            require(cap["case"] == "budget", "Invalid limit case")
            ready["expect"]["budget"] = cap["expect"]
        for case, expected in ready["expect"].items():
            require(re.fullmatch("[a-z_]+", case), "Unexpected name")
            name = "ready-" + case
            paired[name] = expected
            samples[name] = {"token_ready": {**ready["input"]["token_ready"], "case": case}}
    streams = {}
    if has_stream:
        stream = json.loads((lab / "stream-cases.json").read_text(encoding="utf-8"))
        require(len(set(stream["cases"])) == 7, "Unexpected stream cases")
        for case in stream["cases"]:
            require(re.fullmatch("[a-z_]+", case), "Unexpected case")
            streams[f"stream-{case}"] = {"change": {"case": case}}
        for i, probe in enumerate(stream["probes"], 1):
            streams[f"stream-probe-{i}"] = probe
        if has_work:
            extra = json.loads((lab / "work-cases.json").read_text(encoding="utf-8"))
            require(len(extra) == 6, "Unexpected work samples")
            for slug, probe in extra.items():
                require(re.fullmatch("[a-z]+", slug) and len(probe["expect"]) == 6, "Unexpected work case")
                streams[f"stream-work-{slug}"] = probe
        for name, probe in streams.items():
            samples[name] = {"token_stream": {**stream["default"], **probe["change"]}}
    batches = {}
    if has_batch:
        batch = json.loads((lab / "batch-cases.json").read_text(encoding="utf-8"))
        require(len(set(batch["cases"])) == 5 and len(batch["probes"]) == 12, "Unexpected batch cases")
        for case in batch["cases"]:
            require(re.fullmatch("[a-z]+", case), "Unexpected batch case")
            batches["batch-" + case] = {"change": {"case": case}}
        batches["batch-normal"].update(batch["normal"])
        for slug, probe in batch["probes"].items():
            require(re.fullmatch("[a-z]+", slug), "Unexpected batch probe")
            batches["batch-probe-" + slug] = probe
        for name, probe in batches.items():
            samples[name] = {"token_batch": {**batch["default"], **probe["change"]}}
    expanded = {}
    if has_expand:
        spec = json.loads((lab / "expand-cases.json").read_text(encoding="utf-8"))
        review = json.loads((lab / "expand-review.json").read_text(encoding="utf-8"))
        require(review["original"] == pinned["expand_freeze"] and spec["order"] == batch["order"]
                and len(spec["probes"]) == 7, "Unbound expansion comparison")
        for slug, probe in spec["probes"].items():
            require(re.fullmatch("[a-z]+", slug), "Unexpected expansion probe")
            name = "expand-" + slug
            samples[name] = {"token_expand": {**batch["default"], **probe["change"]}}
            expanded[name] = probe
            if slug == "late":
                expanded[name] = {**probe, **{k: review["late"][k] for k in ("groups", "reference_shards")}}
    for name, request in samples.items():
        data = json.dumps(request).encode()
        result = json.loads(subprocess.check_output([binary], input=data, cwd=lab, env={}, timeout=8))
        require(result["synthetic"] is True and result["execution_allowed"] is False
                and result["resource_lease"] is False, "Unexpected report permissions")
        if name in batches or name in expanded:
            kind = "expand" if name in expanded else "batch"
            b = request["token_" + kind]
            probe = (expanded if name in expanded else batches)[name]
            require(result["schema"] == f"tachy.token.{kind}.v1" and result["source"] == "host-" + kind
                    and result["inputs"] == b, "Wrong batch")
            paths = [result[m] for m in batch["order"]]
            starts = 8 if b["case"] in ("normal", "late") else 7
            require(result["comparable"] is (starts == 8), "Partial batch comparison")
            for path in paths:
                t, rows = path["totals"], path["rows"]
                spans = sorted((r["handoff"]["admit_ms"], r["wire_end_ms"]) for r in rows)
                require([r["phase"] for r in rows] == list(range(1, 9))
                        and all(end <= nxt for (_, end), (nxt, _) in zip(spans, spans[1:]))
                        and t["wire_ms"] == sum(y-x for x, y in spans) == 384 // b["wire_kib_ms"]
                        and t["copy_kib"] == 384 and t["charged_kib"] == t["prefetch"] * 48 <= b["root_kib"]
                        and t["final_held_kib"] == b["held_kib"] and t["peak_held_kib"] <= 160
                        and t["unread_kib"] == 48 * (8 - starts) and t["starts"] == starts
                        and t["input_tokens"] == 45 * starts and t["output_tokens"] == 3 * starts
                        and t["readers"] == 12 * starts, f"Broken batch conservation for {name}")
                if name in expanded:
                    groups = sum(r["handoff"]["f_groups"] for r in rows)
                    work = {**spec["per_path"], "groups": groups, "reference_shards": 4 * groups}
                    require(path["work"] == work, f"Unverified detail counts in {name}")
            for key, expected in probe.items():
                if key != "change":
                    values = [[r["handoff"][key + "_ms"] for r in p["rows"]]
                              if key in ("admit", "start") else
                              p["work"][key] if key in ("groups", "reference_shards")
                              else p["totals"][key] for p in paths]
                    require(json.dumps(values) == json.dumps(expected), f"Mismatch {name} {key}")
        if name in streams:
            require(result["schema"] == "tachy.token.stream.v1" and result["source"] == "host-stream"
                    and result["inputs"] == request["token_stream"], "Wrong stream")
            paths = [result[k] for k in ["once", "queued"]]
            for path in paths:
                rows, totals = path["rows"], path["totals"]
                hands = [r["handoff"] for r in rows if r["handoff"]]
                starts = sum(r["outcome"] == "started" for r in rows)
                require([r["phase"] for r in rows] == list(range(1, 9))
                        and totals["starts"] == starts and totals["readers"] == 12 * starts
                        and totals["grants"] == len(hands) and totals["output_tokens"] == 3 * starts
                        and totals["unread_kib"] == 48 * (len(hands) - starts)
                        and totals["charged_kib"] == totals["copy_kib"] == 48 * len(hands)
                        and totals["final_held_kib"] == result["inputs"]["held_kib"]
                        and all(h["f_groups"] == h["index_groups"] for h in hands),
                        f"Broken stream conservation for {name}")
                if has_work:
                    polls = sum(r["checks"][-1]["at_ms"] - r["checks"][0]["at_ms"] + 1 for r in rows)
                    expected = dict(published_shards=64, previews=len(hands)+int(result["inputs"]["case"]=="gap"),
                                    full_plans=2*len(hands), poll_checks=polls)
                    require(path["work"] == expected and totals["checks"] <= polls, f"Inconsistent work {name}")
            for key, expected in streams[name].items():
                if key == "expect":
                    q = result["queued"]
                    phase = expected[3]
                    row = q["rows"][phase-1]
                    actual = [q["totals"]["checks"], q["work"]["poll_checks"], q["totals"]["grants"],
                              phase, row["checks"][-1]["at_ms"], row["outcome"]]
                    require(actual == expected, f"Mismatch {name} {key}")
                elif key != "change":
                    values = [p["rows"][1]["outcome"] if key == "phase2" else p["totals"][key] for p in paths]
                    require(json.dumps(values) == json.dumps(expected), f"Mismatch {name} {key}")
        if name in cases:
            row = [result["totals"][column] for column in reference["columns"]]
            require(result["case"] == name and json.dumps(row) == json.dumps(cases[name]),
                    f"Observation mismatch for {name}")
        if name in paired:
            actual = result["actual"]
            totals = actual["totals"]
            last = result["rows"][-1]
            choice = last["indexed"] or {}
            observed = [sum(last["host"]), sum(last["visible"]), last["sequence"], last["state"],
                        choice.get("group"), choice.get("start_ms"), result["first_difference"],
                        totals["starts"], totals["readers"], totals["unread_bytes"], totals["output"]]
            require(json.dumps(observed) == json.dumps(paired[name]) and
                    result["inputs"] == request["token_ready"] and actual["processes"]["reaped"] == 4
                    and not actual["execution_allowed"] and not actual["resource_lease"],
                    f"Readiness mismatch for {name}")
            case = request["token_ready"]["case"]
            expected_case = case if case in {"stale", "corrupt", "rebound", "revoked", "budget"} else "ready"
            require(actual["case"] == expected_case and ("limit" in result) == (case == "budget"),
                    f"Unexpected actual case for {name}")
            if has_limit and case == "budget":
                require(result["limit"] == cap["limit"] and totals["first_difference"] == "root_limit",
                        "Unobserved root limit")
            elif case != "revoked":
                require(actual["case"] in cases, "Unexpected actual case")
                original = json.loads((root / (actual["case"] + ".json")).read_text())
                require(original == actual, f"Shadow changed actual work for {name}")
        (root / (name + ".json")).write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
    included = " and a supply window" if has_window else ""
    if has_ready:
        included += f" and {len(paired)} readiness comparisons"
    if streams:
        included += f" and {len(streams)} stream comparisons"
    if batches:
        included += f" and {len(batches)} batch comparisons"
    if expanded:
        included += f" and {len(expanded)} expansion comparisons"
    if has_prepare:
        prepared = json.loads((lab / "prepare-cases.json").read_text(encoding="utf-8"))
        output = root / "prepare"
        output.mkdir()
        require(len(prepared["difference"]) == 20, "Missing preparation controls")
        for case, reason in prepared["difference"].items():
            require(re.fullmatch("[a-z_]+", case), "Unexpected preparation case")
            params = {**prepared["default"], "case": case}
            data = json.dumps({"token_prepare": params}).encode()
            raw = subprocess.check_output([binary], input=data, cwd=lab, env={}, timeout=8)
            result = json.loads(raw)
            attempt = result["attempt"]
            require(result["synthetic"] is True and result["execution_allowed"] is False
                    and result["resource_lease"] is False and result["inputs"] == params
                    and result["source"] == "host-prepare" and result["schema"] == "tachy.token.prepare.v1"
                    and attempt["difference"] == reason
                    and attempt["unique"] == int(reason in ("none", "prefix", "release")),
                    f"Preparation mismatch for {case}")
            (output / (case + ".json")).write_bytes(raw)
        included += " and 20 preparation cases"
    print(f"Local checks passed. {len(cases)} process cases, a scheduling comparison{included} in {root}")


if __name__ == "__main__":
    main()
