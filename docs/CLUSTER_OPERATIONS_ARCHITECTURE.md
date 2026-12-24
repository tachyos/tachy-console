# Tachy Console 集群运维视角架构

> 文内版本 **v0.12**（2026-12-23）。

## 核心原则

**数据安全和性能两手都要抓，两手都要硬，数据安全和性能在我们的生态系统中永远都是第一位重要的。**

Tachy Console 面向 Token 工厂和 Agent 工厂智算集群的运维人员。它负责观察和控制整个集群的配置、制品、节点、服务、任务、模型、Profile、Provider、性能、故障和审计。它不能成为逐 Token、逐 Decode、GPU kernel、KV 传输或 Agent 工具执行的同步依赖。

## 1. 集群对象模型

```text
Cluster
  ├── Site / Zone / Rack
  │     └── Node
  │           ├── Device（Metal / CUDA / CPU / ANE）
  │           ├── NodeAgent
  │           ├── Warp Runtime
  │           └── Provider Adapter
  ├── CapacityCell（Loom 的准入与核算范围，绑定获配设备）
  │     └── 推理实例（模型或阶段） → 成员 rank → Node / Device
  ├── Factory（按授权使用一个或多个 Cell 内的服务）
  │     ├── Token Factory
  │     └── Agent Factory
  ├── Model Artifact
  ├── Runtime Image
  ├── Warp Profile
  ├── Deployment Plan
  ├── Loom Run / Quantum / Lease
  ├── TachyInfer Plan / State Contract
  └── Evidence Bundle / Audit Event
```

### Cluster

集群是运维边界和资源汇总边界。它包含节点、故障域、租户范围、策略版本、可用 Provider、模型制品和服务工厂。

### Node

Node 对应物理机或虚拟机，供系统发现设备、绑定资源与管理故障。一次模型部署可以只用节点的部分设备，也可以跨多个 Node。Node 快照必须包含节点身份、操作系统、架构、驱动、运行时、设备、统一内存或显存容量、可用空间、环境纪元、NodeAgent 版本和能力摘要。

Node 快照是带时间和签名的事实。Console 展示快照，不把浏览器字段写回节点。

按 [D-E40 的运营边界](ARCHITECTURE.md)，少数热门模型常驻的生产池优先直接管理裸金属节点。TachyOS 节点系统计划基于 Ubuntu LTS。节点管理方式、外层资源分配与服务封装分别展示。例如同一池内可能有受 Slurm 配额约束的裸机和运行在其上的容器。物理容量、作业获配量和容器可见量有重叠，不能直接相加。

### Cell

Cell 对应 Loom 的 `CapacityCell`，在明确的成员、物理互连、故障范围与外层分配内执行准入、租约、公平和核算。它可以恰好承载一份跨机模型，也可承载多份不同规格的部署。节点、共享网络和供电关系单独显示。一个副本只能按完整且同代的必需成员集合登记一次。服务跨 Cell 部署多份副本时分别核验，不将两个 Cell 的零散设备拼成一份。

### 推理实例与请求余量（D-E42）

按[生态术语](https://github.com/tachyos/tachy-ecosystem/blob/main/docs/GLOSSARY.md)显示“推理实例”，列表简称“实例”，保留 G1、G2 和原组级标识。历史“副本组”用于检索。Cell 是准入和核算范围，Warp Bubble 是执行封体。两份独立模型各用四卡，失去第八卡仍有一份。一个八卡实例内部分四张预填充卡与四张解码卡，失去必需卡则暂停接单。两阶段独立部署时分别显示健康实例和可用配对，不能把阶段数相加作模型数。
一份部署显示模型制品、推理修订、阶段、并行布局、成员及设备代次、组级决定、验证结果、可接单状态、剩余执行槽、KV 余量和共享带宽。分别标记“估计可建”“已预留”“已提交”“服务可用”和“此次状态可消费”。后一步不得由前一步的数量推算。未知、过期和无法访问的事实不能涂成健康，也不自动解释为零。

### Factory

Factory 是面向业务的服务集合。图中的服务授权关系不表示物理从属。一个工厂可使用多个 Cell，一个 Cell 也可按分配与隔离条件承接不同服务。

Token Factory 常见服务包括：

- API Gateway 和认证
- Tokenizer
- 请求路由和负载均衡
- Prefill Worker
- Decode Worker
- KV Cache 或 Tachy Data Layer 访问
- Batch Scheduler
- 安全过滤和输出策略
- Usage、SLO 和审计

Agent Factory 常见服务包括：

- Agent Orchestrator
- Planner 和 Model Worker
- Tool Gateway
- 沙箱执行环境
- Session、Memory 和 StateContract
- 人工审批和升级通道
- 外部副作用结算
- Completion、Usage 和审计

## 2. 镜像、Artifact、Profile、Bubble 的边界

### Runtime Image

Runtime Image 是分发和启动格式，可以是 OCI 镜像，也可以是本机原生安装包、MLX 环境、签名二进制或受控沙箱包。

它包含：

- 根文件系统或运行时包
- Provider 二进制和依赖
- CUDA、Metal 或 CPU 运行库引用
- 启动入口
- SBOM
- 签名
- 不可变 digest

镜像标签不是身份。真正身份是镜像 digest、来源、签名、SBOM 和构建证明。

### Model Artifact

Model Artifact 是模型权重、Tokenizer、配置、量化参数、LoRA 或引擎文件。模型 Artifact 与 Runtime Image 分开管理。

同一 Runtime Image 可以承载不同模型。一个模型也可能需要不同硬件的多个 Engine Artifact。

### Warp Profile

Warp Profile 是不可变的运行契约。它不是镜像，也不等同于容器。

Profile 至少包含：

- `profile_id` 和 `profile_revision`
- Runtime Image digest 或原生 Provider 包引用
- Model Artifact manifest digest
- TachyInfer `InferPlan` 引用
- `BackendVariant` 引用
- Provider ID 和 Provider revision
- 设备架构和运行时 ABI
- CPU、显存、统一内存、磁盘和网络资源契约
- 状态布局和 StateContract 引用
- 沙箱、文件系统和网络出口策略
- 健康检查、正确性测试和回滚策略
- 环境纪元、策略修订和签名

一个 Profile 可以引用 OCI 镜像，也可以引用 M6 原生 MLX/Metal Provider。对于同一个模型，可以有 `profile-m6-mlx`、`profile-spark-tensorrt` 和 `profile-spark-vllm` 等不同修订。

### Warp Bubble

Warp Bubble 是 `ExecutionEnvelope` 的产品名。查看运行中封体时展示关联的 Profile、Activation、资源租约、运行纪元和 fencing token。封体、运行激活与一份推理实例分列，制品另有身份。

### Warp Factor

Warp Factor 是带基线、置信度、环境纪元、策略版本和有效期的调度评分。它不是 Profile 参数，也不是性能承诺。它只能在硬约束通过后参与候选排序。

### Deployment Plan

Deployment Plan 描述从 Artifact 准备到 Canary、健康检查、正确性测试、激活、排空和回滚的过程。它可以部署多个 Profile 和多个 Factory 服务。

## 3. Console 的集群管理能力

### 3.1 Fleet 视图

运维人员需要一个集群总览，而不是只看单个 Run。

总览至少包括：

- 集群、站点、Zone、Rack、Cell
- 节点在线、离线、维护、排空、隔离和故障状态
- CPU、内存、统一内存、显存、磁盘、网络和功耗摘要
- Metal、CUDA、CPU、ANE 等设备能力
- 驱动、CUDA、Metal、MLX、Provider 和 NodeAgent 版本
- 环境纪元和能力快照时间
- 运行中的 Warp Bubble、服务和模型实例
- Loom 租约、队列、积压、拒绝和迁移
- Provider 错误率、取消率、恢复率和 Completion 延迟
- 风险、撤回、证书和策略版本告警

#### 从失联节点到受影响业务（目标验收）

假设八台机器，每台八卡，模型 A 的每份副本需要四台。拓扑图用两个四节点组表示，分别显示“就绪成员 4/4，接单”和“就绪成员 4/4，接单”。点击节点查看所属部署代次、其他必需成员、共同故障点与受影响的阶段。再从同一窗口下钻到租户获准查看的 Run 时间线。敏感缓存键、原始提示词和其他租户身份不进入侧栏或导出。

| 操作或事件 | 预期观察 | 允许的动作 |
|---|---|---|
| 第二组一台失联 | 仍在线 56 卡，第二组不再接单，第一组若独立且仍健康则保留一份。其余三台列为待核销或恢复，不能显示成三台可立即借用 | 查看撤销、隔离与恢复进度，在授权范围内申请排空或重建 |
| 对第一组发起滚动升级预览 | 预演后完整副本可能为零。展示备用组数、服务下限、受影响工作和最长租约，区分计划与实际 | 不满足策略时不执行。恢复容量后基于新事实重新预览审批 |
| 旧成员在新一代上线后报成功 | 历史尝试保留，当前副本数、可用容量和结算不变 | 仅关联原尝试取证，不重放旧命令 |
| 同一八台改成一份八机部署后再失联 | 该部署失去唯一完整副本。与上一布局在线卡数相同，服务余量不同 | 报告无完整副本，按已批准的恢复或降级路径操作 |

所有变更走 Command API，提交时携带期望的策略、组清单与部署代次、授权范围和幂等标识。服务端执行前重新校验，事实漂移、权限不足或数据断档时停止并重新预览。请求已接收、整组已提交、设备已清理、恢复接单和产出恢复均单独跟踪。缺现场证据时仅可查看已知事实和原因，不能从浏览器直接释放 GPU、重置任期或改写服务状态。

### 3.2 Node 管理

- 注册和撤销 NodeAgent
- 能力探测和重新探测
- 维护、排空、恢复和重新加入
- 版本升级和回滚
- Provider 安装、隔离、恢复和版本切换
- 资源配额和租户上限
- 故障域标签管理
- 证书轮换和节点身份状态
- 只读日志摘要和诊断证据
- 失联后的安全状态和重新接管

Console 不直接 SSH，也不把 Docker/Podman socket 暴露给浏览器。节点动作通过签名的 NodeCommand，经 Loom/Warp 的版本、权限、租约和审计链执行。

#### 专用池的变更验证（目标）

对节点池更新驱动或切换模型，控制台关联以下事实。现有模拟快照不能证明物理交接已经完成。

| 时点 | 运营者需要核实 | 异常处理 |
|---|---|---|
| 变更前 | 外层授权与有效期、节点物理拓扑、进程可见设备和预计受影响的常驻实例。记录原版本各租户的请求构成、合格产出与卡时 | 设备归属不清或隔离证据过期时停止扩大变更范围 |
| 排空中 | Loom 已停止新增分配，Warp 和 Provider 分别回报访问终止、在途状态交接、清理和归还范围 | 任务取消不能证明设备空闲。回执不完整的资源保持隔离，不并入可分配容量 |
| 恢复时 | 对照目标版本与节点实际加载结果，检查环境纪元、计划重验、预热及首个合格交付。按获准范围分批恢复流量 | 恢复旧版本也要重验当前设备与授权。旧实例的就绪信号不能证明新实例可用 |
| 复盘时 | 以整个变更窗口比较新旧方案，计入排空、预热、改派、回退与恢复造成的交付损失 | 分别列出引擎内复用、节点内重新分配和已归还外层的容量。仅有局部空闲变化时不计卡时节省 |

### 3.3 Loom 运维

- Cell 和 Factory 调度策略
- 队列、优先级、公平、配额和背压
- Run、Quantum、Lease、Activation 和 run epoch
- 迁移、暂停、恢复、取消、排空和回放
- Warp Factor 基线、有效期和置信度
- 陈旧决策、旧 epoch、过期租约和 fencing 拒绝
- 控制面失联时已授权 Run 的继续或安全结束
- 调度策略版本和变更 diff

### 3.4 TachyInfer 运维

- 模型图和权重制品
- InferPlan 版本和签名
- StateContract 和布局
- BackendVariant 和 Provider 能力
- 编译、预热、重编译和 Replay 计划
- guard、数值容差和回退原因
- vLLM、SGLang、TensorRT-LLM、TGI、DeepSpeed-FastGen 适配状态
- M6 MLX/Metal Provider 状态
- 推理正确性、结构化输出、取消和恢复测试

### 3.5 Warp 运维

- Runtime Profile 注册、审阅、签名、发布和撤回
- Warp Bubble 生命周期
- Provider Activation
- 资源租约和 DeviceMemoryPool 事实
- StateBinding 和 DataObjectRef
- Completion、UsageRecord 和失败分类
- 沙箱、网络出口和文件系统策略
- 镜像 digest、原生包 digest、SBOM 和撤回
- 节点排空、升级、回滚和故障恢复

### 3.6 模型和制品管理

- 模型目录和模型修订
- 权重、Tokenizer、配置、LoRA、Engine 和 Kernel Artifact
- 来源白名单
- SHA-256、签名、SBOM、许可证和漏洞状态
- 租户隔离缓存
- 下载、断点续传、校验、预热、Canary 和回滚
- 兼容矩阵：模型架构、量化、设备、驱动、Runtime ABI 和 Provider
- 撤回和隔离
- 引用计数和运行中制品保护

### 3.7 Factory 业务视图

Token Factory 页面要能看：

- 模型服务和版本
- Prefill/Decode 分工
- 请求队列和连续批处理
- TTFT、TPOT、E2E、吞吐和合格 Token
- KV 命中、复制字节、状态数据和恢复流量
- 灰度实例、健康检查和回滚

Agent Factory 页面要能看：

- Agent 版本和模板
- Model Worker 和工具 Provider
- Tool Intent、Lease、Outcome 和 Completion
- 沙箱状态和外部副作用
- Session、StateContract 和恢复点
- 人工审批、模型建议和不确定结果
- 成功任务、工具等待、JCT 和单位成本

#### 双视角联动验收

从[交互样例与示意图](https://github.com/tachyos/tachy-ecosystem/blob/main/docs/memo/20261222_001_CONSOLE_CLUSTER_LAB/CONSOLE_CLUSTER_LAB_MEMO.md)接入合成事件，随后逐项替换成真实来源。保留列表作为精确查找和无障碍阅读入口。演练明确显示“合成”，不得向真实设备发命令。

| 操作 | 画面与独立预期 |
|---|---|
| 在工厂页框选吞吐下降的时间段 | 同步更新阶段流量、完整组数、共享出口拥塞与核销进度。切到 Agent 时改看成功根任务和工具等待，保留时间窗 |
| 选择一个共享出口 | 高亮所有获准可见的受影响组，按物理路径只计一次带宽。授权不足不显示邻接租户。区分数据未到与整组失联 |
| 下钻一个 Run | 依次展示尝试、计算排队、数据交付、执行和外部动作。对齐同一时基的槽可用与末片可见时刻。两者分别在 80、100 毫秒且其余依赖就绪时，额外等数据 20 毫秒 |
| 切换到故障前后 | 保留原尝试的组与发布边界。新尝试出现时仅合并业务交付，不抹去旧消耗。时钟误差无法区分先后时显示区间与未知原因 |
| 从运行轨迹返回排空预览 | 显示剩余可接单组、受影响任务、阻塞回执和恢复条件。故意更换成员使旧审批失效。切换租户后原深链、游标和异步回包全部重新验权 |

若跨源观察窗不能对齐，只允许逐来源查看明细。采样缺口不能用零填补，不能把同时出现的带宽尖峰直接解释为故障原因。

#### 从集群状态查到经营影响（C43–C45，设计目标）

从[Token 工厂](TOKEN_FACTORY_OPERATIONS.md)打开故障时刻，按部署修订与设备代次还原受损副本、仍在租用的设备、受影响的请求与清理进度。成员不可接单时，计费结束需另有合同或释放依据。缺失遥测的时间段标未知，不能静默归入空闲。

点入同一请求的两次尝试，分别展示原组资源、另组重试、数据等待和一次交付。无采购权限的项目只看获准查看的服务影响和自身用量。返回集群时恢复原时间与范围，旧授权失效则清空旧投影并重新查询。

### 3.8 Tachy Data Layer 视图

Console 需要把数据层作为集群中的独立事实源展示，不能把它隐藏在 Warp 或模型服务的“缓存命中率”字段里。运维人员至少需要看到 `DataDemand`、`DataBudget`、`DataLease`、`PlanBundle`、`TransferRequest` 和 `Completion` 的引用关系，以及以下指标。

- Data-Ready Latency、排队时间、有效带宽和在飞深度
- 数据导致的消费者空闲时间、复制字节、恢复流量和重算量
- `actual_path`、`fallback_reason`、`data_ready_sync` 和 `release_permitted`
- 当前环境纪元、布局指纹、租约／fencing 状态和证据新鲜度
- 可选 `DataPerformanceCommitment` 的需求绑定、类别、有效期、校准版本、验证引用、前置条件、置信度和违约记录

性能承诺页必须明确区分 `Estimate` 和 `Reservation`。Estimate 只影响 Loom 的可解释排序，Reservation 还可以作为满足 deadline 或 `max_queue_wait` 的条件门。两者都不能替代完整性、布局、消费者可见性或数据租约证据。承诺过期、签名不匹配、环境纪元漂移或实际 `Completion` 不满足前置条件时，Console 应显示为不可用或违约，并提供回退和重规划事实。

### 3.9 Loom 动态性能视图

Console 还需要展示 Loom 自己的动态性能感知结果，不能只显示数据层承诺。运维人员至少需要看到以下窗口化指标。

- TTFT、TPOT、E2E、JCT 和 Goodput
- Quantum 排队、租约等待、GPU 空转和 Provider 活跃度
- p50、p95、p99、EWMA、样本数、采样窗口和置信度
- 数据就绪时延、复制字节、重算量、恢复流量和实际路径
- SLO 违约风险、迁移次数、预取误判、失败冷却和节点排空状态
- Loom 动态 Warp Factor、DataPerformanceCommitment、预测误差和实际 Completion

页面必须能区分前馈承诺、实时观测、预测估计和已经提交的结果。单个异常样本不能直接生成无限迁移或扩缩容，所有动态控制动作都应显示触发窗口、策略版本、滞回、冷却和回退方式。

## 4. 控制面分层

```text
Web UI / Model Control API
          │
          ▼
Console API Gateway
  ├── Identity and Scope
  ├── Query Read Model
  ├── Command and Idempotency
  ├── Policy and Approval
  ├── Planner and Dry Run
  ├── Artifact and Profile Registry
  ├── Deployment Workflow
  └── Audit and Evidence
          │
          ├── Loom Control API
          ├── TachyInfer Planner / Provider API
          └── Warp Node Control API
                    │
                    └── NodeAgent → Provider / Sandbox / Device
```

所有控制 API 都采用：

- mTLS 或等价节点身份
- 短期、受众受限令牌
- `request_id`
- `idempotency_key`
- `expected_version`
- `expires_at`
- `tenant_scope`
- `policy_revision`
- `environment_epoch`
- `trace_id`
- 追加式审计事件

UI 和模型都不能直接调用节点 Provider。Console 只调用版本化控制 API。

## 5. Query 和 Command 分离

### Query

Query 读取物化视图，展示带时间、新鲜度、版本和来源的摘要。它不能同步扫描 Provider 热状态，也不能返回 GPU 指针、长期密钥、原始敏感正文或节点私有路径。

### Command

Command 通过异步工作流执行：

```text
提出
  → 身份和范围
  → 目标版本
  → 能力和资源
  → 策略和风险
  → 人工审批
  → Loom 命令
  → Warp 执行
  → 结果验证
  → Evidence Bundle
```

高风险、跨租户、权限变化、网络出口、Profile 撤回、模型激活和不可逆外部副作用默认需要人工审批。关键动作需要双人审批。

## 6. 设计改进

### 6.1 把 Cluster Registry 设为独立权威

节点、设备、能力、版本和环境纪元不能分散在 UI、Loom 和 Warp 的临时结构中。新增 Cluster Registry，负责事实版本和能力快照。

Loom 使用快照进行调度。Warp 在激活前重新验证。Console 展示物化视图。

### 6.2 把 Profile Registry 与 Image Registry 分开

Image Registry 解决分发和供应链。Profile Registry 解决执行契约。两者通过 digest 引用关联，不能相互替代。

### 6.3 把 Deployment Workflow 作为一等对象

模型部署不是一次 API 调用，而是可暂停、重试、回滚、审计和人工批准的工作流。每个阶段必须产生事实事件。

### 6.4 让 NodeAgent 成为唯一节点写入口

Console、模型和 Loom 不直接执行节点 Shell。NodeAgent 接收签名的、有限动作集合的 NodeCommand，并通过 Warp 验证 Activation、资源和 fencing。

### 6.5 Provider RPC 采用统一生命周期协议

所有 Provider 至少实现：

```text
probe
prepare
start
health
submit
stream
cancel
checkpoint
drain
stop
release
```

每个 RPC 都携带 Run、Activation、Quantum、租户、StateContract、Profile revision、Provider revision 和幂等键。

### 6.6 本机与生产使用同一契约

本机可以使用单进程 EventStore、localhost mTLS 豁免配置和本机 Ollama/MLX Provider。生产环境替换为持久化事件总线、真实身份、NodeAgent 和远程 Provider，但请求和证据契约保持一致。

## 7. 能力分级

| 级别 | 能力 | 允许动作 |
|---|---|---|
| L0 | 只读观察 | 查看快照、指标、事件和审计 |
| L1 | 本机开发 | 启动本机服务、模拟节点、运行测试 |
| L2 | 受控运维 | 提交计划、Stage 制品、Canary、排空 |
| L3 | 生产变更 | 激活、迁移、回滚、Provider 隔离 |
| L4 | 紧急安全 | 紧急停止、隔离租户、撤回 Profile |

模型默认 L0，经过授权可生成 L1/L2 提议，不能直接执行 L3/L4。

## 8. 本机可完成与必须外部验证的部分

本机可以完成：

- Loom HTTP 控制服务和本机事件存储
- TachyInfer Provider RPC 和本地 Adapter
- Warp HTTP Node Control 服务
- Cluster Registry 和 NodeAgent 模拟器
- Console 集群读模型和命令流
- Ollama Provider 的真实请求、取消、审计和回放
- MLX/Metal Provider 的 sidecar 适配
- Profile、Image、Artifact 和 DeploymentPlan 注册
- 端到端本机契约、故障注入和回滚测试

需要实机或外部环境验证：

- Spark 上的 CUDA、TensorRT-LLM、vLLM、SGLang 性能
- 多节点网络、证书、故障域和真正迁移
- GPU reset、Provider 崩溃和显存压力
- 生产身份、HA、审计持久化和权限联邦
- M6 直接 Metal kernel 和统一内存性能

## 9. 安全和性能闸门

- Data Layer 性能承诺按 `Estimate` 和 `Reservation` 分层，二者都必须有需求、布局、环境纪元、证据、签名、校准和有效期
- 过期或漂移的可选承诺从调度排序中移除，明确要求的 Reservation 失效时只能拒绝、回退或重规划
- Console 读取承诺和 Completion 的物化视图，不在 GPU、KV 传输、逐 Token 或 Agent 工具热路径同步请求数据层
- 原始 Data-Ready、复制、带宽、恢复和队列观测与校准 penalty 分开保存，便于端到端归因和性能回归审计
- Console 必须分别展示静态基线、仅 Loom 反馈、仅 Data Layer 承诺和联合控制的实验结果，禁止把两者收益混成单一未经验证的性能数字

C34 先验证数据安全、权限、租户、计算正确性、版本、幂等、端口、纪元、fencing、Completion 与回滚。缺证或失败不得进入 C35。通过后按[性能设计](PERFORMANCE.md)同轨迹比较设备利用、有效产出和尾延迟，单独核对受保护租户。

### 9.1 两个视角共用同一组证据

平台运维从集群、Cell、资源池下钻，查看能力覆盖、未分配容量、预留、在用、失联待核销和清理失败。租户管理从项目、工厂、服务与 Run 下钻，查看获准资源、数据域、配额与已生效策略。两者通过有期限的授权和执行回执关联。共享设备只显示获准的资源摘要，不披露共用方身份、工作负载或私有缓存热度。

接入节点只建立受核验的设备记录。先对照请求的 `Shared`、`Partitioned`、`Dedicated` 能力与证据，再审批加入对应资源池。排空时列出受影响范围、待确认的尝试、剩余租约和未清理缓冲。清理失败时保持隔离，容量不回流。

租户暂停时同步展示命令已登记、策略已下发、必需执行点已确认、未确认对象、处置中的外部结果和最终回收。显示期望与生效版本差异及最后一次确认时间。详见[多租户管理](MULTI_TENANCY.md)。

## 10. 设计结论

运维人员可沿节点 → Provider → Image / Artifact → Warp Profile → Warp Bubble → Loom Run / Quantum → Token Factory / Agent Factory 下钻。关联不能证明资源归属或授予管理权限。

每一层有独立身份、版本、证据和回退边界。Console 负责把这些事实呈现为运维人员可以理解和操作的集群视图，同时把所有写操作送入确定性策略和审计链。

## 11. 首个真实接入目标

物理主机是去重键。四台 GPU 主机各有八个加速器卡位和一个 nodev 成员身份，两台 KVBox 只承担存储成员角色。六成员处在同一个 KV 域。一个推理实例可以占用一台或多台主机上的卡位，观测入口只有一个。不能按物理机边界推断模型副本数、Cell 数、Bubble 数或可接单能力。

管理页把六成员的规划、内存、网口、共享池、引擎、部署与业务交付分开核验。先确定已经批准的数据位置和执行环境，再让 Loom 消费有期限的就绪证据。控制台上的权重与预算草稿只变更清单。生产成员变更、数据搬移和设备操作仍要通过正式控制链路。见[接入手册](CLUSTER_MANAGEMENT.md)。

## 更改记录

- v0.12（2026-12-23）　按双角色物理节点、部署实例和共享域组织管理工作区。
- v0.11（2026-12-23）　明确推理实例、执行封体和槽位的层级，以三种部署演示接单数量。
- v0.10（2026-12-23）　更新 Console 集群演练备忘录的链接。
- v0.9（2026-12-22）　增加从组失联到尝试、仍付费资源与合格交付的同窗追踪。
- v0.8（2026-12-22）　增加任务双时间线、共享链路定位及工厂到任务的可操作验收脚本。
- v0.7（2026-12-22）　校正 Cell 与业务工厂的映射，补充四机成组、失联、排空、重建与只读降级验收。
- v0.6（2026-12-21）：按 D-E40 明确原生池的容量归属、变更前后验证和整池运营对照。
- v0.5（2026-12-20）：增加平台与租户双视角、资源池能力证据、排空和暂停覆盖率。

- v0.3（2026-12-19）：增加 Tachy Data Layer 视图、`DataPerformanceCommitment` 的 Estimate/Reservation 语义、违约事实和端到端归因闸门。
- v0.4（2026-12-19）：增加 Loom 动态性能窗口、预测误差、控制动作防抖和四路性能对照视图。
- v0.2（2026-12-19）：补充集群运维对象、模型制品、Runtime Image、Warp Profile、Warp Bubble 和集群控制能力。
- v0.1（2026-12-19）：建立 Tachy Console 面向 Token 工厂和 Agent 工厂运维人员的集群视角。
