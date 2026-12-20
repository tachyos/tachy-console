# Tachy Console Control API

> 文内版本 **v0.6**（2026-12-20）。

## 核心规则

**数据安全和性能两手都要抓，两手都要硬，数据安全和性能在我们的生态系统中永远都是第一位重要的。**

Query API 读取物化视图。Command API 异步、幂等、版本化、可过期、可撤销并且可审计。没有 API 调用可以直接取得 Warp Provider、GPU、节点 Shell、Docker socket 或 Podman socket。

## CLI 边界

集群运维 CLI 的权威入口是 Console，命令名为 `tachyctl`。它和 Web UI、模型控制接口共享同一套 Query API、Command API、策略、审批、审计和 Evidence Bundle。CLI 不直接连接 `tachy-control`、Loom、Warp、NodeAgent、Docker、Podman、GPU 或数据层热路径。

当前本机实现只开放安全只读和预检命令：

```text
tachyctl cluster list
tachyctl node list
tachyctl provider list
tachyctl route list
tachyctl completion list
tachyctl node preview-policy
tachyctl --body-file FILE node register-preview
tachyctl --body-file FILE node heartbeat-preview
tachyctl audit list
tachyctl health
tachyctl verify ports
tachyctl verify preflight
```

`tachyctl verify preflight` 在生产身份、租户隔离、持久化幂等 Command Store、真实 Completion 和回滚工作流未接通时返回 `blocked`，并将 `performance_comparison_allowed` 设为 `false`。它不会把参考服务或演示投影报告为生产集群控制器。

后续写命令仍须通过统一 `ControlCommand` 信封。写入开放顺序是节点注册、维护和排空、制品 staging、Profile 发布、DeploymentPlan 激活、Factory 变更、Run 控制和回滚。每一阶段都必须先通过数据安全、权限、租户、计算正确性、版本、幂等、端口、纪元、fencing、Completion 和回滚闸门。

`tachy-control` 另行保留只读诊断定位。它导出数据层拓扑、目录、热度、SLO 和健康事实，不提供集群管理写命令。Console 的 `ControlFactAdapter` 负责消费 `tachy-control` gRPC/Prometheus 快照，保存来源、版本、`stale`、`partial`、`environment_epoch` 和 `freshness` 后再投影给 Web、CLI 和模型。

## Query API

### Cluster operations query

```text
GET /v1/clusters
GET /v1/clusters/{cluster_id}
GET /v1/clusters/{cluster_id}/nodes
GET /v1/nodes/{node_id}
GET /v1/nodes/{node_id}/capability-snapshots
GET /v1/cells
GET /v1/factories
GET /v1/factories/{factory_id}/services
GET /v1/runtime-images
GET /v1/runtime-images/{image_digest}
GET /v1/warp-profiles
GET /v1/warp-profiles/{profile_id}/revisions
GET /v1/model-artifacts
GET /v1/deployments/{deployment_id}
GET /v1/cluster-events
```

这些接口只读取物化视图。节点和设备信息必须带 `observed_at`、`source_revision`、`environment_epoch`、`freshness` 和事实来源。未重新探测的能力不能用于新的激活审批。

```text
GET /v1/factories
GET /v1/cells
GET /v1/runs/{run_id}
GET /v1/runs/{run_id}/timeline
GET /v1/runs/{run_id}/proposals
GET /v1/resources
GET /v1/providers
GET /v1/warp-factors
GET /v1/runtime-performance/windows
GET /v1/runtime-performance/{run_id}
GET /v1/runtime-performance/{run_id}/predictions
GET /v1/runtime-performance/{run_id}/control-actions
GET /v1/audit-events
GET /v1/replays/{replay_id}
GET /v1/instruction-documents
GET /v1/data-specifications
GET /v1/model-catalog
GET /v1/deployment-plans/{plan_revision}/evidence
GET /v1/data-layer/providers
GET /v1/data-demands/{demand_id}
GET /v1/data-demands/{demand_id}/performance-claims
GET /v1/data-completions/{completion_id}
GET /v1/data-performance-violations
```

所有查询绑定租户、主体、范围、时间窗口和数据脱敏策略。响应携带 `as_of_version`、`as_of_time` 和 `freshness`。

## Command API

```text
POST /v1/commands
GET /v1/commands/{command_id}
POST /v1/commands/{command_id}/approve
POST /v1/commands/{command_id}/reject
POST /v1/commands/{command_id}/revoke
POST /v1/emergency-stop
POST /v1/plan-drafts
POST /v1/plan-drafts/{draft_id}/validate
POST /v1/plan-drafts/{draft_id}/compile
POST /v1/deployment-plans/{plan_revision}/dry-run
POST /v1/deployment-plans/{plan_revision}/stage
POST /v1/deployment-plans/{plan_revision}/approve
POST /v1/deployment-plans/{plan_revision}/activate
POST /v1/deployment-plans/{plan_revision}/rollback
POST /v1/clusters/{cluster_id}/nodes/{node_id}/maintain
POST /v1/clusters/{cluster_id}/nodes/{node_id}/drain
POST /v1/clusters/{cluster_id}/nodes/{node_id}/reprobe
POST /v1/runtime-images/{image_digest}/quarantine
POST /v1/warp-profiles/{profile_id}/revisions/{revision}/publish
POST /v1/warp-profiles/{profile_id}/revisions/{revision}/revoke
POST /v1/factories/{factory_id}/scale
POST /v1/factories/{factory_id}/rollback
POST /v1/data-demands/{demand_id}/replan
```

`POST /v1/commands` 只接受 `ControlCommand`，不接受任意 shell、SQL、Docker CLI、Podman CLI 或 Provider 私有参数。

节点、镜像、Profile 和 Factory 命令都必须经过同一个 Command envelope。Console 将命令交给 Loom、Warp 或 NodeAgent 的版本化控制接口，不能从 API handler 直接执行系统命令。命令至少携带 `cluster_id`、`node_id` 或 `factory_id`、目标版本、幂等键、过期时间、策略版本、环境纪元和回滚引用。

模型部署端点只接受版本化的 `PlanDraft`、`DeploymentPlan` 和 `plan_revision`。`stage` 执行来源、签名、摘要、许可证、SBOM、能力和资源校验并把制品放入隔离缓存。`activate` 通过 Loom 生成下载、预热、Canary、健康检查和测试 Run，再由 Warp 绑定已经验证的 Profile。控制台不直接连接 Docker socket 或节点 Shell。

```json
{
  "command_id": "cmd-20261217-0001",
  "tenant_id": "tenant-a",
  "principal": {
    "type": "model_agent",
    "id": "ops-assistant"
  },
  "subject_ref": "run:run-123",
  "action": "propose_pause_run",
  "scope": {
    "factory_id": "factory-a",
    "cell_id": "cell-01"
  },
  "requested_changes": {
    "reason": "provider error rate exceeded policy threshold"
  },
  "reason": "model proposal requires human review",
  "expected_version": "run-version-42",
  "idempotency_key": "idem-20261217-0001",
  "expires_at": "2026-12-17T03:00:00Z",
  "approval_ref": null,
  "policy_revision": "policy-17"
}
```

## Model Control API

模型工具分为三类

- `read_only`，只读快照和审计摘要
- `proposal`，生成 ControlProposal，不产生执行事实
- `approval_request`，请求人工审批，不批准自身提议

每个工具声明以下元数据

```text
tool_id
risk_level
required_scopes
input_schema
output_schema
side_effect_class
freshness_requirement
approval_requirement
```

模型输出需要通过 JSON Schema、主体范围、目标版本、风险和有效期检查。自由文本不能成为命令参数。

## 审批规则

- 低风险、可逆、范围明确的动作只有在显式委托及已验证的自动策略下才允许自动执行。当前本机参考审批逻辑不能证明自动授权。
- 暂停、恢复、取消和重新排队默认保留人工可见性。
- 跨 Cell 迁移、Profile 撤回、网络出口、权限、配额和外部副作用需要人工审批。
- High、Critical 必须由提议者之外的两名人类独立批准。涉及高价值数据、跨租户资源、权限、网络出口、Profile 撤回和不可逆副作用时至少按 High 处理。
- 过期、撤销、目标版本或策略修订变化时旧批准失效。编辑后生成新意图，执行前重新检查。

## 事件

控制台必须关联以下事件

```text
ModelAdvice
ControlProposal
ContextChecked
PolicyDecision
HumanReview
LoomCommand
WarpActivation
Completion
UsageRecord
AuditCorrection
```

事件采用追加式存储，任何更正都产生新事件。事件包含 `trace_id`、`command_id`、`proposal_id`、`run_id`、`run_epoch`、主体、策略版本和结果。

## 性能约束

- Query API 不读取 GPU、Provider 或节点实时热状态。
- 运行事实先写入事件或读模型投影，再供 UI 和模型读取。
- UI 使用分页、摘要和增量事件。
- Command API 默认异步返回，不等待推理完成。
- 模型 Worker 不占用 Token Provider 的 GPU 配额。
- 控制台故障期间，仅允许在仍然有效的本地授权、租约和额度内继续执行。
- Data Layer 查询使用带版本和有效期的快照，不进入 Token、Decode 或 GPU 数据热路径。
- `DataPerformanceCommitment` 必须携带需求引用、类别、环境纪元、布局指纹、校准引用、证据引用、签名、验证引用、前置条件摘要和过期时间。
- `Reservation` 的违约只能触发预定义回退或重规划，不能改写 `Completion` 的正确性语义。
- 原始毫秒、字节和带宽不直接混入 Warp Factor，必须使用可审计的校准引用。
- 动态性能窗口必须包含 `observed_at`、`window_start`、`window_end`、`sample_count`、`environment_epoch`、`policy_revision`、`confidence` 和 `calibration_ref`。
- 动态控制动作必须记录触发事实、滞回、最小驻留、失败冷却、迁移预算和回退动作。
- Console 展示前馈承诺、运行时观测、预测估计和实际 Completion，不能将四类事实混为一个性能分数。

## PlanDraft 和 DeploymentPlan

- 人工和模型都通过 `PlanDraft` 提交意图、说明手册引用、数据规范引用、模型修订、假设和配置。
- 确定性 Planner 根据节点能力、ArtifactManifest、策略和预算生成不可变 `DeploymentPlan`。
- 配置文件是可导出、可审计和可重放的权威输入。图形和表单都必须回写为版本化文本或 JSON Patch。
- 模型不能提供任意下载 URL、命令、私钥、临时令牌、来源白名单变更或自批准字段。
- 激活失败、健康检查失败、摘要漂移、签名撤回和版本漂移必须进入可观察的失败或回滚状态。

## 多租户扩展提案

[租户治理](MULTI_TENANCY.md)复用 7311 服务与 `ControlCommand`，下列路由和 CLI 是 C36–41 的设计清单，当前未开放。

```text
GET  /v1/me/scopes
GET  /v1/tenants
GET  /v1/tenants/{tenant_id}
GET  /v1/tenants/{tenant_id}/projects
GET  /v1/tenants/{tenant_id}/memberships
GET  /v1/tenants/{tenant_id}/delegations
GET  /v1/tenants/{tenant_id}/quotas
GET  /v1/tenants/{tenant_id}/isolation
GET  /v1/tenants/{tenant_id}/usage
GET  /v1/tenants/{tenant_id}/policy-status
POST /v1/tenant-drafts/validate
POST /v1/tenant-drafts/preview
POST /v1/commands
```

| CLI 提案 | 服务端职责 |
|---|---|
| `tachyctl tenant list`、`tachyctl tenant describe` | 仅返回授权范围，逐项和计数均先过滤。命令行指定租户只是选择目标 |
| `tachyctl tenant validate`、`tachyctl tenant preview` | 校验版本化文本、返回差异、影响、审批条件与有效期，无状态写入、无批准效力 |
| `tachyctl quota show`、`tachyctl isolation verify`、`tachyctl usage report` | 显示当前版本与实际回执，保留未确认、迟到或缺证的状态 |

沿用 `subject_ref` 标识目标租户或成员。`scope` 扩展项目、数据域、资源池、用途与受众。创建租户须先有平台级创建授权并分配不可复用的目标标识。`principal` 和委托链由认证层确定，客户端字段仅作一致性核对。服务器依据动作计算风险，绑定 `expected_version`、`policy_revision`、`expires_at`、`idempotency_key`、规范化差异摘要与回退范围。`approval_ref` 只能关联服务端验证过的审批集合，不能由模型自填。节点注册不授予项目权限。

缺少认证时拒绝。无权访问具体对象与对象不存在采用一致的外部响应。仅向已授权主体返回版本或意图冲突。批准、提交、已接收和生效分别报告，重试前重验身份、范围、版本、撤销代次和期限。读缓存、游标、订阅与导出绑定授权快照，降权或切换时失效。旧客户端不能理解必需范围时只能拒绝或保持原有受限预览。

## 更改记录

- v0.6（2026-12-20）：补全现有只读命令，列出租户接口提案、命令绑定、审批与查询边界。
