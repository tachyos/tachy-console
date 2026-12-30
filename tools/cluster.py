#!/usr/bin/env -S python3 -IB
"""Local operator workflows. No HTTP writes, remote commands or node credentials."""
from __future__ import annotations

import argparse
import fcntl
import json
import os
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from management_plan import Problem, load, members, require, save, summary, validate


def proposed(cluster, domain):
    """User-selected hardware profile. This function is never called from the server."""
    nodes = [dict(id=f"gpu-{i:02d}", role="nodev", weight=1, gpu_count=8,
                  gpu_model="RTX-6000D-Blackwell", gpu_gb=84, pool_gib=None) for i in range(1, 5)]
    nodes.extend(dict(id=f"kvbox-{i:02d}", role="kvbox", weight=1, gpu_count=0,
                      gpu_model=None, gpu_gb=None, pool_gib=None) for i in range(1, 3))
    return validate(dict(schema="tachy.cluster.v1", cluster=cluster, domain=domain, generation=1,
                         nodes=nodes, models=[dict(id=name, precision=precision, weights_bytes=None)
                                             for name, precision in [("DeepSeek-V4.1-Flash", None),
                                                                     ("GLM-5.3", "FP16"),
                                                                     ("GLM-5.3-Flash", None)]],
                         instances=[]))


def proposed_l20_demo(cluster, domain):
    """2026-12-30 演示形态（.237 双 L20 顶替未到位 GPU 机）：1×nodev 双 L20＋2×kvbox。"""
    nodes = [dict(id="node237", role="nodev", weight=1, gpu_count=2,
                  gpu_model="NVIDIA-L20", gpu_gb=46, pool_gib=None)]
    nodes.extend(dict(id=n, role="kvbox", weight=1, gpu_count=0,
                      gpu_model=None, gpu_gb=None, pool_gib=None) for n in ("dot33", "dot34"))
    return validate(dict(schema="tachy.cluster.v1", cluster=cluster, domain=domain, generation=1,
                         nodes=nodes, models=[dict(id="Qwen2.5-7B-Instruct", precision="BF16",
                                                   weights_bytes=15236121088)],
                         instances=[]))


def assign(plan, args):
    allocations = []
    for value in args.cards:
        node, _, cards = value.partition("=")
        try:
            numbers = [int(index) for index in cards.split(",")]
        except ValueError:
            raise Problem("物理卡参数应为 节点=卡号,卡号") from None
        allocations.append(dict(node=node, cards=numbers))
    plan["instances"].append(dict(id=args.instance, model=args.model, node=args.node, engine="0" if args.engine is None else args.engine,
                                  tp=args.tp, pp=args.pp, allocations=allocations))
    plan["generation"] += 1
    return validate(plan)


def apply(path, draft, generation):
    """All writers use this lock and must advance the *whole* inventory by one."""
    directory = os.open(path.parent, os.O_RDONLY | os.O_DIRECTORY)
    try:
        fcntl.flock(directory, fcntl.LOCK_EX)
        current = load(path)
        candidate = load(draft)
        require((current["cluster"], current["domain"]) == (candidate["cluster"], candidate["domain"]),
                "变更集群或共享域请用独立的清单与观测目录")
        require(current["generation"] == generation and candidate["generation"] == generation + 1,
                "代次冲突，请重新加载并递增一代")
        save(path, candidate, replace=True)
        return candidate
    finally:
        os.close(directory)


class Once(argparse.Action):
    def __call__(self, parser, namespace, value, option_string=None):
        if getattr(namespace, self.dest, None) is not None:
            parser.error(f"duplicate {option_string}")
        setattr(namespace, self.dest, value)


def main(argv=None):
    parser = argparse.ArgumentParser(description="本地集群清单管理。只影响 Console 视图。", allow_abbrev=False)
    actions = parser.add_subparsers(dest="action", required=True)
    for name, help_text in (
        ("init", "创建规划清单，不登记任何运行实例"), ("check", "检查清单及卡分配"),
        ("assign", "增加 vLLM 实例并输出下一代草稿"), ("apply", "核对代次后原子替换本地清单"),
        ("inventory", "导出不含端点的 Connector 清单"), ("ingest", "核对并接收一份公开观测"), ("receive", "从可信标准输入接收一个来源的连续观测"),
        ("records", "导出空白运营资料结构，或只读检查已脱敏的记录"),
        ("snapshot", "读取观测，输出与管理页相同的快照"), ("cell", "按成员、实例、rank 和尝试核对本地证据"),
    ):
        p = actions.add_parser(name, help=help_text, allow_abbrev=False)
        if name != "init":
            p.add_argument("--cluster", action=Once, type=Path, required=True, metavar="PATH")
        else:
            p.add_argument("--profile", action=Once, choices=("rtx6000d-4x8", "l20-demo-236"), required=True)
            p.add_argument("--cluster", action=Once, required=True, metavar="ID")
            p.add_argument("--domain", action=Once, required=True)
        if name in ("init", "assign", "inventory"):
            p.add_argument("--output", action=Once, type=Path, required=True)
        if name == "apply":
            p.add_argument("--draft", action=Once, type=Path, required=True)
            p.add_argument("--expect-generation", action=Once, type=int, required=True)
        if name == "records":
            files = p.add_mutually_exclusive_group(required=True)
            files.add_argument("--output", action=Once, type=Path, help="新建空白结构，不注入任何身份、时间或任务")
            files.add_argument("--input", action=Once, type=Path, help="只读核对运营记录")
        if name in ("snapshot", "cell"):
            p.add_argument("--observations", action=Once, type=Path)
        if name in ("ingest", "receive"):
            p.add_argument("--observations", action=Once, type=Path, required=True)
        if name == "receive":
            binding = p.add_mutually_exclusive_group(required=True)
            binding.add_argument("--node", action=Once, help="只接收该主机的 Warp 实时观测")
            binding.add_argument("--link", action=Once, help="只接收该主机的一份网卡观测流")
            binding.add_argument("--instance", action=Once, help="只接收该实例的 Infer 实时观测")
            for option in ("agent", "budget", "topology", "member", "runtime", "deployment", "requirements"):
                binding.add_argument("--" + option, action=Once, metavar="ID", help=f"固定接收 {option} 的观测对象")
            binding.add_argument("--traces", action="store_true", help="只接收授权尝试窗口")
        if name == "ingest":
            p.add_argument("--input", action=Once, required=True, help="公开观测文件，- 代表标准输入")
            p.add_argument("--baseline", action="store_true", help="将 bench_serve 作为历史基线接收")
        if name == "assign":
            for field in ("instance", "model", "node"):
                p.add_argument("--" + field, action=Once, required=True)
            p.add_argument("--engine", action=Once)
            p.add_argument("--tp", action=Once, type=int, required=True)
            p.add_argument("--pp", action=Once, type=int, required=True)
            p.add_argument("--cards", action="append", required=True, metavar="NODE=0,1,...")
    args = parser.parse_args(argv)
    try:
        if args.action == "init":
            plan = (proposed_l20_demo if args.profile == "l20-demo-236" else proposed)(args.cluster, args.domain)
            save(args.output, plan)
        elif args.action == "receive":
            from management_import import receive
            kind, owner = ("host", args.node) if args.node is not None else ("live", args.instance)
            if args.link is not None:
                kind, owner = "link", args.link
            for option in ("agent", "budget", "topology", "member", "runtime", "deployment", "requirements"):
                if getattr(args, option) is not None:
                    kind, owner = option, getattr(args, option)
            if args.traces:
                kind, owner = "traces", None
            for receipt in receive(args.cluster, args.observations, kind, owner, sys.stdin.buffer):
                print(json.dumps(receipt), flush=True)
            return
        elif args.action == "ingest":
            from management_import import ingest
            print(json.dumps(ingest(args.cluster, args.observations, args.input, args.baseline)))
            return
        elif args.action == "apply":
            plan = apply(args.cluster, args.draft, args.expect_generation)
        else:
            plan = load(args.cluster)
            if args.action == "records":
                import time
                import management_records as records
                from management_plan import read_file
                if args.output:
                    save(args.output, records.blank(plan))
                    print(json.dumps({"template": True, "applied": False}))
                else:
                    doc = read_file(args.input, records.LIMIT)
                    require(records.validate_records(doc, plan) <= time.time_ns() // 1_000_000, "采样时间超前")
                    print(json.dumps(dict(applied=False, revision=doc["revision"],
                                          counts={key: len(doc[key]) for key in records.COLUMNS})))
                return
            if args.action == "assign":
                plan = assign(plan, args)
                save(args.output, plan)
            elif args.action == "inventory":
                save(args.output, members(plan))
            elif args.action in ("snapshot", "cell"):
                from management_observations import snapshot
                result = snapshot(plan, args.observations)
                print(json.dumps(result["cell"] if args.action == "cell" else result, allow_nan=False))
                if args.action == "cell" and result["cell"]["state"] != "available":
                    raise Problem("计算联合核对程序不可用或清单过大")
                return
        print(json.dumps(dict(cluster=plan["cluster"], domain=plan["domain"], generation=plan["generation"],
                              **summary(plan)), ensure_ascii=False))
    except KeyboardInterrupt:
        raise SystemExit(130) from None
    except FileExistsError:
        raise SystemExit("目标已存在，请另选路径。") from None
    except Problem as exc:
        raise SystemExit(str(exc)) from None
    except OSError:
        raise SystemExit("清单读写失败，请检查文件、目录与权限。") from None


if __name__ == "__main__":
    main()
