"""Validated operator input for the Console. No service discovery or demo defaults."""
from __future__ import annotations

import ipaddress
import json
import os
from pathlib import Path
import re
import stat
import tempfile

MAX_INT = (1 << 53) - 1
MAX_PLAN = 131072
PLAN_KEYS = "schema cluster domain generation nodes models instances"
NODE_KEYS = "id role weight gpu_count gpu_model gpu_gb pool_gib"
MODEL_KEYS = "id precision weights_bytes"
INSTANCE_KEYS = "id model node engine tp pp allocations"
ID = re.compile(r"[A-Za-z0-9][A-Za-z0-9_.-]{0,63}", re.ASCII)


class Problem(ValueError):
    """Short, public diagnostic. Do not include untrusted keys, values or paths."""


def require(valid, message="格式或数值无效"):
    if not valid:
        raise Problem(message)


def integer(n, low=0, high=MAX_INT):
    return type(n) is int and low <= n <= high


def identifier(value):
    if not isinstance(value, str) or not ID.fullmatch(value):
        return False
    try:
        ipaddress.ip_address(value)
        return False
    except ValueError:
        return True


def engine_id(value):
    return (isinstance(value, str) and re.fullmatch(r"0|[1-9][0-9]{0,4}", value)
            and int(value) <= 65535)


def exact(value, keys, message="字段缺失或有额外字段"):
    require(type(value) is dict and set(value) == set(keys.split()), message)


def _object(pairs):
    result = dict(pairs)
    require(len(result) == len(pairs), "JSON 存在重复字段")
    return result


def _invalid(_):
    raise Problem("JSON 不能包含非有限数值")


def decode(raw):
    try:
        return json.loads(raw.decode("utf-8"), object_pairs_hook=_object, parse_constant=_invalid)
    except Problem:
        raise
    except (ValueError, RecursionError, OverflowError):
        raise Problem("请输入有效的 UTF-8 JSON") from None


def read_bytes(path, limit, *, directory=None):
    fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK, dir_fd=directory)
    try:
        info = os.fstat(fd)
        require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1 and 0 < info.st_size <= limit,
                "文件必须为独立、非空且未超限的普通文件")
        with os.fdopen(fd, "rb", closefd=False) as data:
            raw = data.read(limit + 1)
        current = os.fstat(fd)
        require(len(raw) == info.st_size == current.st_size and info.st_mtime_ns == current.st_mtime_ns,
                "文件写入中，请原子替换后刷新")
        return raw
    finally:
        os.close(fd)


def read_file(path, limit=MAX_PLAN):
    return decode(read_bytes(path, limit))


def _entries(entries, keys, low, high, label):
    require(type(entries) is list and low <= len(entries) <= high, f"{label}清单数量超出范围")
    result = {}
    names = set()
    for row in entries:
        exact(row, keys, f"{label}缺少字段或有额外字段")
        key = row["id"]
        require(identifier(key) and key.lower() not in names, f"{label}标识无效或重复")
        result[key] = row
        names.add(key.lower())
    return result


def _placement(item, nodes, models, occupied):
    require(type(item["model"]) is str and item["model"] in models, "实例必须引用已登记的模型")
    require(engine_id(item["engine"]), "引擎序号应为 0 到 65535 的十进制字符串")
    require(integer(item["tp"], 1, 256) and integer(item["pp"], 1, 64), "TP 和 PP 必须为正整数")
    rows = item["allocations"]
    require(isinstance(rows, list) and 1 <= len(rows) <= len(nodes), "实例须指定各主机的物理卡号")
    selected = set()
    count = 0
    for row in rows:
        exact(row, "node cards", "卡分配须给出节点和卡号列表")
        name = row["node"]
        require(identifier(name) and name in nodes and name not in selected, "分配节点未知或重复")
        selected.add(name)
        size = nodes[name]["gpu_count"]
        cards = row["cards"]
        require(type(cards) is list and 0 < len(cards) <= size, "卡数量超出节点容量")
        for gpu in cards:
            require(integer(gpu, 0, size - 1), "物理卡号越界")
            require((name, gpu) not in occupied, "物理卡重复分配")
            occupied.add((name, gpu))
            count += 1
    require(identifier(item["node"]) and item["node"] in selected, "观测入口必须在实例的节点中")
    require(count == item["tp"] * item["pp"], "实例卡数须与 TP × PP 相等")


def validate(plan):
    exact(plan, PLAN_KEYS, "清单顶层字段不完整或有额外字段")
    require(plan["schema"] == "tachy.cluster.v1", "清单版本未知")
    require(identifier(plan["cluster"]) and identifier(plan["domain"]), "集群或共享域标识无效")
    require(integer(plan["generation"], 1), "代次必须为正整数")
    nodes = _entries(plan["nodes"], NODE_KEYS, 1, 64, "节点")
    for row in nodes.values():
        require(row["role"] in ("nodev", "kvbox"), "共享域角色未知")
        require(integer(row["weight"], 0, 16), "共享域权重必须为 0 到 16 的整数")
        require(row["pool_gib"] is None or integer(row["pool_gib"], 1, 2**20), "主机池 GiB 预算无效")
        if row["role"] == "kvbox":
            require(integer(row["gpu_count"], 0, 0) and row["gpu_model"] is None and row["gpu_gb"] is None,
                    "此版本的 KVBox 独立于 GPU 计算主机")
        else:
            require(integer(row["gpu_count"], 1, 256) and integer(row["gpu_gb"], 1, 65535),
                    "GPU 节点需填写卡数与单卡标称 GB")
            require(identifier(row["gpu_model"]), "GPU 型号标识无效")
    require(any(row["weight"] for row in nodes.values()), "共享域至少需要一个正权重成员")
    models = _entries(plan["models"], MODEL_KEYS, 0, 64, "模型")
    for row in models.values():
        require(row["precision"] in (None, "FP16", "BF16", "FP8", "INT8", "INT4", "FP4", "mixed"),
                "精度未知时请填 null")
        require(row["weights_bytes"] is None or integer(row["weights_bytes"], 1),
                "权重字节数须为正整数或 null")
    instances = _entries(plan["instances"], INSTANCE_KEYS, 0, 128, "实例")
    occupied, identities = set(), set()
    for row in instances.values():
        _placement(row, nodes, models, occupied)
        # A host has one fixed metrics endpoint. Two names for one engine
        # would double count the exact same set of cumulative counters.
        source = row["node"], row["engine"]
        require(source not in identities, "同一主机上的观测引擎重复")
        identities.add(source)
    return plan


def load(path):
    return validate(read_file(path))


def members(plan):
    return {"cluster": plan["cluster"], "domain": plan["domain"], "generation": plan["generation"],
            "members": [dict(node=n["id"], role=n["role"], weight=n["weight"]) for n in plan["nodes"]]}


def summary(plan):
    devices = [node for node in plan["nodes"] if node["gpu_count"]]
    return dict(hosts=len(plan["nodes"]), nodev=len(devices), kvbox=len(plan["nodes"]) - len(devices),
                gpus=sum(n["gpu_count"] for n in devices),
                nominal_gb=sum(n["gpu_count"] * n["gpu_gb"] for n in devices),
                allocated_gpus=sum(row["tp"] * row["pp"] for row in plan["instances"]),
                models=len(plan["models"]), instances=len(plan["instances"]))


def save(path: Path, value, *, replace=False):
    """Owner-only atomic write. New destinations are installed with no clobber."""
    data = (json.dumps(value, indent=2, ensure_ascii=True, allow_nan=False) + "\n").encode()
    if len(data) > MAX_PLAN:
        data = (json.dumps(value, separators=(",", ":"), allow_nan=False) + "\n").encode()
    require(len(data) <= MAX_PLAN, "输出清单超出 128 KiB")
    fd, name = tempfile.mkstemp(dir=path.parent, prefix=".cluster-")
    try:
        with os.fdopen(fd, "wb") as stream:
            stream.write(data)
            stream.flush()
            os.fsync(stream.fileno())
        if replace:
            os.replace(name, path)
            name = None
        else:
            os.link(name, path)
    finally:
        if name is not None:
            os.unlink(name)
