# Tachy Console

> AI 工厂的人机协同管理、监督和控制台设计仓。当前版本是 v0.4 设计与 Rust 服务骨架，不宣称已有生产实现。

## 核心原则

**数据安全和性能两手都要抓，两手都要硬，数据安全和性能在我们的生态系统中永远都是第一位重要的。**

任何 UI、API、模型建议、提示词、策略、命令和实现都必须先保护数据身份、权限、完整性、隔离、可回退和审计，再在相同安全边界内追求性能。性能收益不能换取数据泄露、错误计算、权限扩大、不可审计副作用或未经验证的正确性。

## 系统定位

Tachy Console 是 Loom Orchestrator 的控制与监督面。它为人工用户提供简洁的运行管理界面，为大模型提供受限的 Query API 和 Control Proposal API，并把所有改变运行事实的动作交给 Loom 的策略、租约、版本和 fencing 边界。

Tachy Console 不直接连接 Warp Provider、GPU、Docker socket、Podman socket、节点 Shell 或 Tachy 数据库。控制台故障、模型 Worker 故障和观测故障不能阻塞已经授权的 Run。

```text
人工用户界面
      │
      ▼
Tachy Console API
  ├── Query API → 物化读模型
  ├── Command API → Loom 策略和命令入口
  ├── Model Control Adapter → 只读工具和提议工具
  └── Audit and Trace → 追加式审计
      │
      ▼
Loom Orchestrator → Warp Runtime → Provider / GPU / Sandbox
```

## 目录

- `docs/CORE_PRINCIPLES.md` 核心原则和设计闸门
- `docs/ARCHITECTURE.md` 控制台、API、模型、人工监督和数据流
- `docs/CONTROL_API.md` Query、Command、Proposal、Approval 和审计合同
- `docs/PROMPT_POLICY.md` 默认提示词、模型输入、脱敏和提示注入防护
- `docs/SECURITY.md` 身份、权限、审批、敏感数据和审计
- `docs/PERFORMANCE.md` 物化读模型、异步命令、资源预算和性能门
- `docs/VALIDATION.md` C0—C6 设计、实现和验收路线
- `docs/DEV_PLAN.md` Console 与 Web 工作台开发计划
- `docs/MODEL_DEPLOYMENT_AND_PLAN_WORKBENCH.md` 模型部署、制品供应链和文本优先编排工作台
- `docs/CLUSTER_OPERATIONS_ARCHITECTURE.md` 集群运维、节点、工厂、镜像、Profile 和服务化架构
- `docs/REVIEW_MATRIX.md` 对 Loom、Warp 和跨仓文档的审阅结果
- `schema/` Control API、模型建议、审批和追加式审计的版本化 JSON Schema
- `examples/` 模型提议、人工审批和安全回退示例
- `prompts/defaults/` 所有默认提示词，均包含核心原则提醒
- `crates/` Rust 合同、策略和 API 服务骨架
- `ui/` Web UI 边界和页面设计

High 和 Critical 风险控制命令采用两名不同人工复核者审批。模型只能提出建议，不能批准或直接执行，提议人本人和服务主体也不能充当高风险复核者。

## 当前实现边界

当前提交建立 Rust workspace、版本化 Schema、默认提示词和设计文档，并实现本机策略参考状态机、PlanDraft/DeploymentPlan 确定性规划器和无构建依赖的文本优先 Web 原型。尚未实现生产 Web UI、Console API 服务、策略存储、身份接入、模型 Worker、事件投影或多租户部署。原型不连接生产 API，也不直接触发节点副作用。

## 检查

```sh
python3 tools/check_design.py
cargo test --workspace --locked
```

## 开源策略与许可

本仓库依据 Apache License 2.0 开源，完整条款见 `LICENSE`。

我们保留调整、修改开源策略和许可条款的权利。调整后的策略和条款适用于其公布后的版本；既有版本仍以发布时附带的许可条款为准。

## 版本记录

- v0.6（2026-12-19）：增加集群运维视角、Cluster/Node/Factory 对象、Runtime Image 与 Warp Profile 边界、C8-C12 下一阶段服务化计划。
- v0.5（2026-12-19）：加入本机 Ollama 小模型演示网关、PlanDraft 校验、核心原则注入、真实模型输出审计和操作手册。演示服务只绑定 localhost，不宣称生产 API。
- v0.4（2026-12-18）：加入 TachyInfer 计划、框架选择和推理证据监督。

- v0.3（2026-12-18）：加入模型制品获取、验证、部署、测试、回滚、文本优先编排工作台、北大红视觉令牌以及 M6/Spark 联合开发计划。
- v0.2（2026-12-18）：实现模型提议、人工审批、High/Critical 双人审批、主体隔离和执行后验证的本机策略状态机。
- v0.1（2026-12-17）：建立 Tachy Console 设计、Rust 服务骨架、控制合同、默认提示词、人工监督和安全性能验收边界。
