# Tachy Console 架构设计

> 文内版本 **v0.12**（2026-12-19）。
> 设计定位：Tachy 生态的人机协同管理、监督和控制面。

## 0. 核心原则

**数据安全和性能两手都要抓，两手都要硬，数据安全和性能在我们的生态系统中永远都是第一位重要的。**

控制台只在控制和监督面工作。它不能成为 Token、Decode、GPU、KV 或数据传输热路径的同步依赖。它不能通过简单易用的界面降低安全边界，也不能因为模型控制方便而绕过确定性策略和人工审批。

## 1. 组件边界

跨仓引用和计划边界遵循生态权威文档 `tachy-ecosystem/docs/CONTRACT_REFERENCE_AND_PLAN_BUNDLE_BRIDGE.md`。Console 展示并审计部署级 `InferPlan`、`BackendVariant`、`RuntimeProfile`、`LogicalPlan` 和 `PlanBundle` 的引用及证据，不把 `IncrementalPlan` 当作调度执行计划，也不复制数据层对象身份。签名和摘要规范化时，非推理 Warp Profile 的两个推理引用字段使用显式 `null`，省略字段只作为兼容输入。

```text
人工用户界面
      │
      ▼
Console API
  ├── Query API → Read Model
  ├── Command API → Policy and Approval
  ├── Model Control Adapter
  └── Audit and Trace
      │
      ▼
Loom Orchestrator
  ├── Factory / Cell / Run
  ├── Lease / Fencing / Recovery
  └── Schedule / Warp Factor
      │
      ▼
Warp Runtime
  ├── Warp Bubble / Activation / Quantum
  ├── Provider / Sandbox
  └── StateBinding / Completion
      │
      ▼
Tachy Data Layer and AI Providers
```

集群运维扩展见 [`CLUSTER_OPERATIONS_ARCHITECTURE.md`](CLUSTER_OPERATIONS_ARCHITECTURE.md)。Console 的核心对象从单个 Run 扩展为 Cluster、Site、Zone、Cell、Node、Device、Factory、Runtime Image、Model Artifact、Warp Profile、Warp Bubble、Loom Run 和 TachyInfer Plan。扩展保持 Query 与 Command 分离，浏览器和模型仍然不能直接连接节点、Provider 或设备。

| 组件 | 权威和职责 | 禁止取得的权限 |
|---|---|---|
| Console UI | 展示快照、时间线、风险、审批和性能 | 节点 Shell、Provider socket、GPU 句柄、原始密钥 |
| Query API | 读取物化视图和受控审计摘要 | 同步扫描热数据或复制敏感正文 |
| Command API | 接收版本化、幂等、可过期的控制命令 | 直接修改 Run 权威 |
| Policy Engine | 身份、范围、版本、能力、预算和风险判断 | 被模型输出或浏览器字段覆盖 |
| Approval Engine | 人工审批、双人审批、撤销和过期 | 静默批准高风险动作 |
| Model Adapter | 只读查询和候选提议 | 直接执行命令或扩大能力 |
| Audit and Trace | 追加事件、关联模型、人工和运行事实 | 删除或静默改写历史 |

## 2. 两条 API 路径

### 2.1 Query API

Query API 读取由 RunEvent、Activation、Completion、UsageRecord 和资源事件异步投影生成的物化读模型。它支持分页、摘要、时间范围和租户范围，不直接进入 Loom Journal、Warp 本地状态或 Tachy 数据库热路径。

### 2.2 Command API

Command API 接收 `ControlCommand`，执行以下流程

```text
提出
  → 身份和范围检查
  → 目标版本检查
  → 硬约束和策略检查
  → 风险分级
  → 人工审批或确定性自动批准
  → Loom 命令
  → Warp 执行授权合同
  → 结果验证和审计
```

命令使用 `command_id`、`idempotency_key`、`expected_version`、`expires_at`、`run_id` 和 `run_epoch`。陈旧快照、重复命令、已撤销命令和过期命令都必须被拒绝。

## 3. 模型控制接口

模型接口默认只读。允许的工具包括

- Factory、Cell、Run 和 Warp Bubble 快照
- 事件时间线和失败摘要
- Provider 能力和 Profile 摘要
- 资源、租约和 Warp Factor 摘要
- 确定性回放结果

模型可以提出暂停、恢复、取消、重新排队、迁移、Provider 隔离和容量调整建议。提议不产生执行事实，必须携带事实引用、目标版本、风险、置信度、有效期和回退方式。

MCP 可以作为工具协议适配器。Console API 仍是本生态的授权和审计边界。MCP 工具发现不能替代调用时授权，工具描述、外部文档和模型输出均按不可信输入处理。

## 4. 人工监督

### 4.1 监督状态机

```text
Proposed
  → ContextChecked
  → PolicyChecked
  → AwaitingHuman
  → Approved
  → Executing
  → Executed
  → Verified

PolicyChecked → Rejected
AwaitingHuman → Expired
Approved → Revoked
Executing → Uncertain
```

高风险操作必须经过人工审批。跨租户资源、权限变化、网络出口、Profile 撤回、高价值数据和不可逆外部副作用需要双人审批。

### 4.2 人工界面

审批界面必须显示

- 主体和主体类型
- 模型版本和策略版本
- 输入事实引用
- 目标对象和版本
- 硬约束检查结果
- Warp Factor、基线和置信度
- 资源影响和数据范围
- 外部副作用风险
- 回退方式和有效期
- 已执行结果和偏差

批准操作绑定命令摘要和 `expected_version`。浏览器页面刷新或内容变更不能改变已批准命令的语义。

## 5. 数据安全设计

- 人工用户、模型代理、服务账号和节点使用不同主体类型。
- 会话凭据和工具凭据使用短期、受众受限的令牌。
- 模型上下文只包含授权范围内的摘要和版本化引用。
- 长期密钥、GPU 指针、MR、QP、文件描述符和节点路径不得进入 UI、模型上下文或可迁移状态。
- 工具输出、检索内容和模型输出进入模型前必须脱敏并标记为不可信。
- 所有命令和审批使用追加式审计事件。
- 紧急停止使用独立安全通道，仍需记录主体、范围、理由和结果。
- 控制台不能直接连接 Docker socket、Podman socket、节点 Shell、Provider 或 GPU。
- 模型部署审批页必须显示 TachyInfer `InferPlan`、`StateContract`、`BackendVariant`、所选推理框架、Provider revision、运行时 ABI、制品摘要、状态布局、Replay 条件和同轨迹性能证据。

## 6. 性能设计

- Query API 只读取物化视图。
- Command API 默认异步返回 `accepted`、`pending` 或 `rejected`。
- UI 使用批量、分页、摘要和背压。
- 模型 Worker 使用独立 CPU、内存、网络和请求预算。
- 模型调用只在 Run 准入、阶段切换、异常、迁移候选和人工确认边界发生。
- Console API、模型 Worker、审计导出和观测系统故障不阻塞已授权 Run。
- 所有控制台资源成本独立计量。

## 7. 失败和回退

| 故障 | 控制台行为 | 系统行为 |
|---|---|---|
| Read Model 延迟 | 标记快照时间和新鲜度 | 不允许旧快照直接审批高风险命令 |
| Policy Engine 失联 | 禁止高风险命令 | 已授权 Run 继续按既有租约运行 |
| Model Worker 失联 | 隐藏模型提议入口 | 确定性规则和人工流程继续可用 |
| 审计服务失联 | 进入有界本地缓冲 | 已授权事实按安全策略提交并告警 |
| 命令执行不确定 | 显示 `Uncertain` | 查询、补偿或人工处理，禁止自动重放 |
| Console API 失联 | UI 进入只读或不可用状态 | Loom 和 Warp 不依赖其继续热路径 |

## 8. 实现边界

v0.2 提交设计、Schema、默认提示词、Rust workspace 骨架和离线检查，并落档模型制品获取、部署计划、文本优先编排工作台和北大红视觉基线。当前已实现本机 PlanDraft/DeploymentPlan 确定性规划器、ArtifactManifest 控制面校验、本机 Ollama 小模型演示网关和无构建依赖的静态 UI 原型。尚未实现生产 Web UI、持久化 Console API、Cluster Registry、NodeAgent RPC、策略存储、身份接入、事件投影、隔离缓存、模型 Worker 或多租户部署。模型部署的对象、流程、API 和验收门见 [`MODEL_DEPLOYMENT_AND_PLAN_WORKBENCH.md`](MODEL_DEPLOYMENT_AND_PLAN_WORKBENCH.md)。集群运维对象、Profile/Image 边界和下一阶段服务化路线见 [`CLUSTER_OPERATIONS_ARCHITECTURE.md`](CLUSTER_OPERATIONS_ARCHITECTURE.md)。

## 更改记录

- v0.12（2026-12-19）：增加 Loom/Warp 类型化推理引用硬门的只读审计展示，Console 不复制引用解析权威，并显示旧 Schema 兼容读取状态。

- v0.3（2026-12-18）：加入 TachyInfer 计划、后端变体和框架证据审批展示。
- v0.4（2026-12-19）：增加集群运维视角、Cluster/Node/Factory 对象、Runtime Image 与 Warp Profile 分层和 NodeAgent 控制边界。
- v0.6（2026-12-19）：增加 Loom 动态性能感知视图和前馈承诺、反馈观测、预测估计、Completion 的分层展示原则。

- v0.1（2026-12-17）：建立 Tachy Console 的控制台、模型接口、人工监督、数据安全和性能旁路化设计。
- v0.2（2026-12-18）：加入模型部署工作流、制品校验、文本优先计划工作台、北大红视觉基线和 M6/Spark 联合开发边界。
