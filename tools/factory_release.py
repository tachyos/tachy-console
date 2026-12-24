"""Local release transitions and validation of the Host's synthetic evidence.

Only the group, phase and entry revision are durable inputs. All model bytes,
verification, task routing and membership proofs belong to the Rust projection.
"""
from __future__ import annotations

import re

_PRE = ("probed", "staged", "published", "canary", "failed")
_PHASES = (*_PRE, "active", "interrupted", "restored")
_STEPS = {
    "reprobe": (None, "probed", "模拟重新探测已排空组的全部成员，保持停止接单。"),
    "stage": ("probed", "staged", "核验并暂存演练制品，尚未发布运行配置。"),
    "publish": ("staged", "published", "核验演练配置、提供方和推理引用，发布候选配置，仍不接单。"),
    "canary": ("published", "canary", "演练灰度样例全部通过，等待人工确认激活。"),
    "bad_canary": ("published", "failed", "演练灰度失败，已注入一项输出差异。只记录失败，禁止激活。"),
    "activate": ("canary", "active", "为整组启用新代次，开放演练候选 v2 接单，保留旧尝试记录。"),
}
ACTIONS = frozenset((*_STEPS, "abort", "revert"))
_INPUT = {"group", "phase", "since"}
_PROOF = _INPUT | {"members", "generation", "cell", "manifest", "variant", "artifact_digest",
                  "profile_digest", "canary_cases", "canary_passed", "outputs"}
# Frozen sample identity and exact trial outputs. Never accept an internally
# consistent chain that started with a different staged model.
_ARTIFACT = "sha256:ec60cda5305c3c975fca0266faa85c1a329f72c6c3a2fab0f61c7814839b09cf"
_OUTPUTS = [[1], [4, 11, 17], [10, 11, 14, 17], [28, 56, 35, 8, 17]]
_FAILED = [_OUTPUTS[0], _OUTPUTS[1], [10, 11, 14, 18], _OUTPUTS[3]]


def valid_target(state, target):
    width = 8 if state["layout"] == "single8" else 4
    return (type(target) is str and re.fullmatch(r"G[1-4]", target) is not None
            and int(target[1]) * width <= len(state["nodes"]))


def validate_input(state):
    if "rollout" not in state:
        return
    r = state["rollout"]
    if (type(r) is not dict or r.keys() != _INPUT or not valid_target(state, r["group"])
            or r["phase"] not in _PHASES or type(r["since"]) is not int
            or not 2 <= r["since"] <= state["revision"]
            or (r["phase"] == "restored" and r["since"] != state["revision"])):
        raise ValueError("invalid release checkpoint")


def transition(state, candidate, before, action, target):
    """Called after validation of the group, current projection and fleet cleanup."""
    current = candidate.get("rollout", {})
    phase = current.get("phase")
    if current and current["group"] != target:
        return state, "rollout_group", f"当前演练发布绑定 {current['group']}，不能跨组接续。"
    if action == "abort" and phase in _PRE:
        del candidate["rollout"]
        return candidate, "allowed", "中止本次演练发布，目标组仍保持排空。可另行恢复或重新探测。"
    if action == "revert" and phase in ("active", "interrupted"):
        new_phase = "restored"
        reason = "演练重新验证基线 v1，以新代次恢复整组。旧尝试与原交付记录不变。"
    elif action in _STEPS and phase == _STEPS[action][0]:
        _, new_phase, reason = _STEPS[action]
    elif phase == "failed":
        return state, "rollout_failed", "演练灰度未通过。请先中止本次发布，再重新探测。"
    else:
        return state, "rollout_phase", "当前演练发布阶段不支持此操作，请核对发布顺序和指定组。"

    group = before["groups"][int(target[1]) - 1]
    if phase != "active" and group["state"] != "drained":
        return state, "group_not_drained", "请先在「计算节点」排空目标组，确认全部成员在线且已归还设备。"
    # Reconciled, interrupted groups can restore the baseline even when the
    # last protector is drained. Every other promotion needs a serving peer.
    if phase != "interrupted" and not any(g["id"] != target and g["ready"] for g in before["groups"]):
        return state, "protection_required", "需要另一完整组继续接单，请先恢复保护组。"
    candidate["rollout"] = {"group": target, "phase": new_phase, "since": candidate["revision"]}
    if action in ("activate", "revert"):
        for node in candidate["nodes"]:
            if node["node"] in group["members"]:
                node.update(state="ready", generation=candidate["revision"])
    return candidate, "allowed", reason


def member_change(state, candidate, before, node, action):
    """Handle a change to the target group without reviving its last binding."""
    r = candidate.get("rollout")
    if not r:
        return None
    group = before["groups"][int(r["group"][1]) - 1]
    if node["node"] not in group["members"]:
        return None
    if r["phase"] in _PRE:
        return state, "rollout_locked", "该组已绑定演练候选。请先中止发布，再变更组内节点。"
    if r["phase"] == "active":
        r.update(phase="interrupted", since=candidate["revision"])
        cause = "节点失联，原组设备待核销" if action == "fail" else "组已排空，设备已归还"
        return candidate, "allowed", f"演练发布中断。{cause}。须核对清理结果，再明确回退基线。"
    if group["state"] == "drained":
        return state, "rollout_interrupted", "演练发布已中断，原组已排空。请在部署页回退基线。"
    if action == "recover" and all(n["state"] == "ready" for n in candidate["nodes"]
                                   if n["node"] in group["members"]):
        node["state"] = "drained"
        return candidate, "allowed", "模拟确认原代清理完成，整组保持排空。请在部署页核验并回退基线。"
    return None


def _integer_list(actual, expected):
    return type(actual) is list and all(type(x) is int for x in actual) and actual == expected


def _verify_groups(view):
    """Cross-check only the fixed lab layouts. Never select replicas here."""
    width = 8 if view["layout"] == "single8" else 4
    groups, nodes = view["groups"], view["nodes"]
    if len(groups) * width != len(nodes):
        raise ValueError("release inventory mismatch")
    for i, g in enumerate(groups):
        members = nodes[i * width:(i + 1) * width]
        cell = "C2" if i >= 2 or (view["layout"] == "split4" and i == 1) else "C1"
        ready = sum(n["state"] == "ready" for n in members)
        lost = any(n["state"] == "offline" for n in members)
        expected = "ready" if ready == width else "fenced" if lost else "drained"
        if (g["id"] != f"G{i+1}" or g["cell"] != cell or g["state"] != expected
                or not _integer_list(g["members"], [n["node"] for n in members])
                or g["ready"] is not (ready == width)
                or type(g["ready_members"]) is not int or g["ready_members"] != ready
                or type(g["generation"]) is not int or g["generation"] != max(n["generation"] for n in members)
                or type(g["pending_gpus"]) is not int or g["pending_gpus"] != (width * 8 if lost else 0)):
            raise ValueError("release group mismatch")
    if sum(g["pending_gpus"] for g in groups) != view["pending_gpus"]:
        raise ValueError("release cleanup mismatch")


def _verify_proof(state, view):
    r = state["rollout"]
    proof = view["rollout"]
    phase = r["phase"]
    group = view["groups"][int(r["group"][1]) - 1]
    if (type(proof) is not dict or proof.keys() != _PROOF
            or any(type(proof[k]) is not type(r[k]) or proof[k] != r[k] for k in _INPUT)
            or not _integer_list(proof["members"], group["members"]) or proof["cell"] != group["cell"]
            or type(proof["generation"]) is not int or proof["generation"] != group["generation"]
            or not re.fullmatch("[a-f0-9]{64}", proof["manifest"])
            or proof["variant"] != ("v1" if phase == "restored" else "v2")):
        raise ValueError("unbound release evidence")
    members = [n for n in state["nodes"] if n["node"] in group["members"]]
    if len(view["groups"]) < 2 or any(n["generation"] > state["revision"] for n in members):
        raise ValueError("invalid release inventory")
    if r["since"] == state["revision"] and phase != "interrupted":
        protected = any(g["ready"] and g["id"] != r["group"] for g in view["groups"])
        if view["pending_gpus"] or (phase != "restored" and not protected):
            raise ValueError("release has no protection")
    if phase in _PRE:
        if group["state"] != "drained" or group["generation"] >= r["since"]:
            raise ValueError("unverified candidate")
    elif phase == "interrupted":
        if group["ready"] or (group["state"] == "fenced" and any(n["state"] == "drained" for n in members)):
            raise ValueError("unreconciled interruption")
    elif not group["ready"] or any(n["generation"] != r["since"] for n in members):
        raise ValueError("release generation mismatch")
    material = phase not in ("probed", "interrupted")
    if proof["artifact_digest"] != (_ARTIFACT if material else ""):
        raise ValueError("invalid sample identity")
    if material and phase != "staged":
        if not re.fullmatch("sha256:[a-f0-9]{64}", proof["profile_digest"]):
            raise ValueError("invalid profile digest")
    elif proof["profile_digest"] != "":
        raise ValueError("unexpected profile digest")
    expected = _OUTPUTS if phase in ("canary", "active", "restored") else _FAILED if phase == "failed" else []
    cases = len(expected)
    if (type(proof["canary_cases"]) is not int or type(proof["canary_passed"]) is not int
            or type(proof["outputs"]) is not list or len(proof["outputs"]) != cases
            or not all(_integer_list(row, fixed) for row, fixed in zip(proof["outputs"], expected))
            or (proof["canary_cases"], proof["canary_passed"]) != (cases, cases - int(phase == "failed"))):
        raise ValueError("invalid release trial")


def _verify_continuity(left, right):
    if left["group"] != right["group"]:
        return
    changed = left["generation"] != right["generation"]
    if changed == (left["manifest"] == right["manifest"]):
        raise ValueError("release manifest mismatch")
    if left["profile_digest"] and right["profile_digest"]:
        if changed == (left["profile_digest"] == right["profile_digest"]):
            raise ValueError("profile binding mismatch")


def verify(state, view, previous=None, preparing=False):
    """Validate fresh and replayed projections, rejecting old or partial reports."""
    if ("rollout" in state) != ("rollout" in view):
        raise ValueError("release evidence missing or unexpected")
    action = state.get("change", {}).get("action")
    if not preparing and action not in ACTIONS and "rollout" not in state:
        return
    validate_input(state)
    _verify_groups(view)
    if "rollout" in state:
        _verify_proof(state, view)
        if previous and "rollout" in previous:
            _verify_continuity(previous["rollout"], view["rollout"])
    if action in ACTIONS and action not in ("activate", "revert"):
        if not previous or any(previous.get(k) != view.get(k) for k in ("nodes", "groups", "runs", "next_work")):
            raise ValueError("isolated release changed service")
