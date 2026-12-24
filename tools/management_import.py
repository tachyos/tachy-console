"""Operator-initiated local handoff. Accept only a complete public result, never a raw probe."""
from __future__ import annotations

import fcntl
import json
import os
from pathlib import Path
import sys
import tempfile
import time

import management_cell as cell
import management_evidence as evidence
import management_ingress as ingress
import management_profiles as profiles
import management_records as records
from management_observations import LIMITS, expected, open_directory
from management_plan import Problem, decode, load, read_bytes, require
from management_samples import SCHEMA, SOURCE, check


def route(plan, document, baseline=False):
    if not isinstance(document, dict):
        require(isinstance(document, list) and not baseline, "需要观测对象")
        for name, kind, target in expected(plan):
            if kind == "evidence":
                return name, kind, target
        raise Problem("未登记旁路证据文件")
    for name, kind, target in expected(plan):
        if kind == "evidence":
            continue
        if document.get("schema") != SCHEMA[kind]:
            continue
        if kind in SOURCE and document.get("source") != SOURCE[kind]:
            continue
        if kind in profiles.OBJECTIVES and document.get("objective") != profiles.OBJECTIVES[kind]:
            continue
        if baseline != (kind == "baseline"):
            continue
        key = "node" if kind in ("host", "pool", "link", *cell.HOST) else "model" if kind in ("model", *profiles.OBJECTIVES) else "instance"
        if target is None or target["id"] == document.get(key):
            return name, kind, target
    raise Problem("来源或清单归属不符。--baseline 仅适用于客户端压测摘要")


def allow_replace(fd, name, kind, new):
    try:
        previous = decode(read_bytes(name, LIMITS[kind], directory=fd))
    except FileNotFoundError:
        return True
    if kind == "evidence":
        return previous != new
    require(type(previous) is dict, "目标不是既有观测")
    fields = ["schema", "cluster", "domain"]
    if kind in cell.SPEC:
        fields.append("source")
        if kind in cell.HOST:
            fields.append("node")
        elif kind in cell.INSTANCE:
            fields.append("instance")
    elif kind in SOURCE:
        fields.extend(["source", "instance"])
    elif kind in ("connector", "candidate"):
        fields.append("instance")
    elif kind in ("host", "pool", "link"):
        fields.append("node")
    elif kind in profiles.OBJECTIVES:
        fields.extend(["source", "model", "objective"])
    elif kind == "model":
        fields.append("model")
    require(all(new[key] == previous.get(key) for key in fields), "目标位置另有来源")
    generation = previous.get("generation")
    require(type(generation) is int and 0 < generation <= new["generation"], "已有观测的代次较新或未知")
    # JSON booleans and floats can compare equal to integers in Python.
    # Only an exact repeat (modulo key order and whitespace) is idempotent.
    if previous == new and json.dumps(previous, sort_keys=True) == json.dumps(new, sort_keys=True):
        return False
    if generation == new["generation"]:
        if kind in cell.SPEC:
            key = cell.SPEC[kind][2]
            try:
                old = {"at": previous["observed_at_ms"], "body": previous[key]}
                fresh = {"at": new["observed_at_ms"], "body": new[key]}
                require(cell.advances(kind, old, fresh), "观测代次、进程或部署决定回退")
            except (KeyError, TypeError, AttributeError):
                raise Problem("无法校验既有观测") from None
        if kind == "operations":
            require(records.advances(previous, new), "发布方、修订号或采集时间冲突")
            return True
        def timestamp(record):
            if kind in SOURCE and record.get("error") is None:
                return record.get("end_ms")
            return record.get("observed_at_ms")
        stamp = timestamp(previous)
        require(type(stamp) is int and 0 < stamp < timestamp(new), "拒绝倒序或同一采样时间的不同观测")
    return True


def ingest(cluster: Path, directory: Path, source: str, baseline=False):
    limit = max(LIMITS.values())
    data = sys.stdin.buffer.read(limit+1) if source == "-" else read_bytes(Path(source), limit)
    return _store(cluster, directory, data, baseline)


def receive(cluster: Path, directory: Path, kind, owner, stream):
    """Consume a bounded NDJSON stream on a trusted, operator-supplied pipe.

    Pin the source when opening the stream. No lock survives a line. Transport
    authentication and lifecycle belong to the caller, never to the browser.
    """
    plan = load(cluster)
    require(kind in ("host", "link", "live", *cell.HOST, *cell.INSTANCE, "traces"), "不支持该观测流")
    fixed = next((name for name, key, target in expected(plan)
                  if kind == key and (target["id"] if target else None) == owner), None)
    require(fixed is not None, "清单没有指定的观测对象")
    limit = LIMITS[kind]
    seen = False
    while True:
        data = stream.readline(limit + 1)
        if not data:
            require(seen, "没有收到观测")
            return
        require(data.endswith(b"\n") and len(data) <= limit, "观测行未完成或超出上限")
        yield _store(cluster, directory, data, False, (plan, fixed))
        seen = True


def _publish(fd, directory, cluster, plan, name, data):
    out, tmp = tempfile.mkstemp(prefix=".import-", dir=directory)
    try:
        with os.fdopen(out, "wb") as stream:
            stream.write(data)
            stream.flush()
            os.fsync(stream.fileno())
        require(load(cluster) == plan, "清单已变化，请核对新代次")
        os.replace(os.path.basename(tmp), name, src_dir_fd=fd, dst_dir_fd=fd)
        tmp = None
    finally:
        if tmp is not None:
            Path(tmp).unlink(missing_ok=True)


def _store(cluster, directory, data, baseline, pinned=None):
    require(0 < len(data) <= max(LIMITS.values()), "观测文件为空或过大")
    document = decode(data)
    fd = open_directory(directory)
    try:
        fcntl.flock(fd, fcntl.LOCK_EX)
        plan = load(cluster)
        name, kind, target = route(plan, document, baseline)
        if pinned is not None:
            require((plan, name) == pinned, "清单或观测来源已改变，请重新核对采集端")
        require(len(data) <= LIMITS[kind], "观测文件过大")
        now = time.time_ns() // 1_000_000
        if kind == "evidence":
            result = evidence.read(data, now_ms=now)
            require(result.get("state") in ("current", "partial", "stale", "future"),
                    "拒绝格式、时钟或归属不符的旁路证据")
        else:
            try:
                result = check(document, kind, target, plan, now)
            except (ValueError, TypeError, OverflowError):
                raise Problem("拒绝格式、时钟或归属不符的观测") from None
        # An explicitly dated live failure supersedes the preceding window.
        # Undated failures and unsuccessful offline conversions are never imports.
        failed = kind in ("live", "link") and result["state"] == "error" and "timestamp" in result
        require(kind == "evidence" or failed or result["state"] in ("static", "historical", "current", "partial"),
                "只导入未过期的原始采样、静态模型配置或历史测量")
        if kind in cell.SPEC:
            cell.validate_body(plan, name, result, now)
        if not allow_replace(fd, name, kind, document):
            return dict(file=name, changed=False, state=result["state"])
        # Preserve the checked representation. Never follow a destination link
        # or use a filename supplied by the sender.
        if kind == "agent":
            receipt = ingress.receipt(fd, name, data, document, now, LIMITS[kind])
            _publish(fd, directory, cluster, plan, ingress.filename(name), receipt)
        _publish(fd, directory, cluster, plan, name, data)
        return dict(file=name, changed=True, state=result["state"])
    finally:
        os.close(fd)
