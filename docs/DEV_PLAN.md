# Tachy Console 与 Web 工作台开发计划

> 文内版本 **v0.14**（2026-12-19）。

## 0. 核心原则

**数据安全和性能两手都要抓，两手都要硬，数据安全和性能在我们的生态系统中永远都是第一位重要的。**

## 1. 开发策略

跨仓合同桥接工作跟随生态 `BR1–BR6` 计划。Console 先实现引用的只读展示、迁移状态和证据关联，再提供命令操作。模型生成的配置不能绕过引用格式、租户边界、签名、环境纪元和人工审批。BR5 是 tachy-kv 数据层映射适配器，BR6 是性能与安全双门。Console 的引用展示必须遵循 Loom v0.5 与 Warp v0.3 的统一 Schema pattern，非推理 Profile 的引用在摘要视图中显示为显式 `null`，推理引用分别限制为 `tachy-infer:infer-plan` 和 `tachy-infer:backend-variant`。Loom/Warp 的 Rust 验证器拒绝旧 opaque 引用和错误属主 kind，Console 只展示验证结果，不自行重解释引用。v0.5/v0.3 是新执行合同入口，旧 Schema 只能用于兼容读取。

采用纵向切片。每个切片从计划输入、确定性校验、Loom 命令、Warp 执行到审计和回滚形成闭环，再扩大模型、节点和 UI 范围。控制台使用 Rust 服务端和 TypeScript Web UI。UI 框架首选 SvelteKit，最终选择以首个无障碍和性能门为准。

配置文件是任务编排的权威表示。说明手册和数据规范是模型生成计划时的受控上下文。可视化图和表单是配置的派生视图，不能产生绕过 Schema 和策略的隐式动作。

## 2. 阶段与出口条件

| 阶段 | 主要工作 | 出口条件 |
|---|---|---|
| C0 合同 | PlanDraft、ArtifactManifest、DeploymentPlan、EvidenceBundle Schema 与示例 | Schema 往返、未知字段拒绝、敏感字段扫描通过 |
| C1 规划器 | 文档引用、模型提议、确定性 Planner、资源干运行 | 同一输入得到同一计划摘要，陈旧版本和越权计划被拒绝 |
| C2 Artifact Service | 已完成控制面白名单来源、摘要、签名、SBOM、许可证、租户和撤回校验切片。隔离缓存和下载恢复仍待实现 | 下载中断、摘要失败、撤回和缓存并发测试通过 |
| C3 M6 Provider | Metal/MLX/Core ML 能力探测、统一内存预算和本地模型部署 | 已完成 Warp 只读 Metal 能力探测。小模型启动、正确性、内存压力和回滚仍待 Provider 实现 |
| C4 Spark Provider | `/usr/local/cuda/bin/nvcc` 探测、CUDA/TensorRT Profile、Docker 适配器 | 已完成 Spark 只读 CUDA/架构探测。小模型启动、版本漂移拒绝和回滚仍待实机 Provider |
| C5 文本优先 UI | 已完成静态 PlanDraft 编辑、校验、派生流程图和北大红视觉原型。服务端审批和 Schema 诊断仍待接入 | 无拖拽依赖完成部署，键盘和屏幕阅读器门通过 |
| C6 联合流程 | 已完成本机 Ollama 小模型真实推理演示网关。PlanDraft 校验、核心原则注入、模型白名单和输出审计已可运行。M6 与 Spark 双节点下载、部署、测试、证据包和回滚仍待实现 | M6 与 Spark 双节点流程可重放，控制台失联不影响已授权运行 |
| C7 双模型案例 | EvidenceBundle、Spark 分析、M6 复核和人工批准工具执行 | 无敏感数据越界，质量、延迟、成本和安全证据齐全 |
| C8 集群运维控制面 | Cluster/Node/Device/Cell/Factory Read Model、NodeAgent RPC、运行时镜像和 Warp Profile Registry、集群命令与审计 | 本机多节点模拟器可观察、排空、重探测、发布 Profile、部署模型和回滚，所有命令可重放 |
| C9 真实服务化 | Loom HTTP、TachyInfer Provider RPC、Warp Node Control RPC、持久事件投影和 Console API | localhost 端到端服务可启动，服务崩溃、重复命令、旧 epoch 和半完成部署可恢复 |
| C10 M6 Metal Provider | MLX/Metal/Core ML 适配、统一内存预算、模型加载、取消、流式完成和安全释放 | M6 上真实小模型由 Warp Profile 启动，内存和正确性证据可导出 |
| C11 Spark Provider | CUDA/TensorRT/vLLM/SGLang Provider、NodeAgent 受控部署、版本矩阵和回滚 | Spark 上真实小模型通过 Profile 激活，能力漂移和 GPU reset 可安全拒绝或回退 |
| C12 工厂运营 | Token Factory 与 Agent Factory 服务模板、灰度、扩缩容、SLO、成本、工具审批和双节点协同 | 运维人员可从 Console 完成模型部署、工厂发布、运行、测试、排空、回滚和审计 |

### 数据层性能承诺专项

Console 的集群视图必须把 Tachy Data Layer 的标准对象和 Loom 的调度证据关联起来。它只展示和审计 `DataPerformanceCommitment`，不把它变成第二套数据权威。

| 任务 | 产出 | 验收 |
|---|---|---|
| C13.1 | DataDemand、DataBudget、DataLease、PlanBundle、TransferRequest、Completion 关联读模型 | 通过 `demand_id → plan_id → transfer_id → completion_id` 追踪，租户和脱敏边界正确 |
| C13.2 | Estimate/Reservation 展示、校准和有效期 | 过期、签名、环境纪元或布局漂移时标记不可用，不进入激活建议 |
| C13.3 | DataPerformanceViolation 与回退工作流 | 违约只产生性能事实，能触发预定义回退／重规划，不能修改 Completion 正确性 |
| C13.4 | 端到端归因看板 | 分开原始观测与校准 penalty，按同模型、同硬件、同轨迹比较 Data-Ready、TTFT、TPOT、Goodput、复制和恢复成本 |

### Loom 动态性能感知专项

| 任务 | 产出 | 验收 |
|---|---|---|
| C14.1 | Loom RuntimePerformanceWindow 读模型 | 展示 run、epoch、时间窗口、样本数、p95、Goodput、置信度和校准引用 |
| C14.2 | 前馈承诺与反馈观测联合视图 | 清楚区分 DataPerformanceCommitment、运行时观测、预测估计和 Completion |
| C14.3 | 动态控制审计 | 展示触发事实、最小驻留、滞回、冷却、迁移预算和回退动作 |
| C14.4 | 四路性能对照 | 静态基线、仅 Loom、仅 Data Layer 承诺和联合控制使用同轨迹、同质量、同硬件比较 |

## 3. 实施顺序

1. 先完成 C0 和 C1，固定配置身份、版本和审计边界。
2. 再完成 C2，所有后续模型部署只能使用 Artifact Service。
3. C3 与 C4 并行开发，Provider 通过相同的 Warp 合同接入。
4. C5 使用模拟的 Read Model 和 Command API 与后端并行开发。
5. C6 只在两个 Provider 的最小启动、取消、恢复和回滚门通过后开展。
6. C7 采用脱敏故障诊断案例，暂不开放生产写操作和任意联网工具。
7. C8 先实现本机 Cluster Registry、NodeAgent mock 和持久化前的事件投影，再接真实 Loom/Warp/TachyInfer RPC。
8. C9 使用 localhost HTTP/gRPC 与进程级故障注入，合同不因本机部署方式而改变。
9. C10 优先完成 M6 Metal/MLX Provider。C11 使用 Spark 只读事实快照作为准入，真实变更通过人工确认。
10. C12 最后开放工厂级写操作，先完成只读、dry-run、Canary 和回滚，再允许生产激活。
11. C13 先完成数据层承诺读模型和 Loom 证据关联，再开放 Reservation 可行性门。Estimate 和 Reservation 都必须保留无承诺回退，对照实验未完成前不得写入性能提升宣传。

## 4. 每阶段通用门

- 数据范围、主体、租户、版本、过期时间和幂等键可审计。
- 下载、部署、运行和测试均有确定性失败分类和回滚路径。
- 性能测量包括安全拒绝、内存压力、复制字节、热路径影响和控制面开销。
- 模型建议只生成结构化候选，不能生成 Shell、Docker CLI、私钥或任意 URL。
- 高风险激活和外部副作用保留人工审批，必要时双人审批。
- 每个阶段至少提供一次负向测试，证明错误计算和越权动作无法被性能路径绕过。

## 5. 当前节点事实

本机 M6 采用原生 Apple Provider 开发。Spark `222.29.100.59` 作为 CUDA Provider 开发节点，当前探测到 `aarch64`、`/usr/local/cuda/bin/nvcc`、CUDA 13.0.88、Docker 29.2.1、cgroup v2 和 NVIDIA Container Runtime。版本与驱动发生变化时必须重新生成能力快照，不以本表替代节点证明。

## 更改记录

- v0.14（2026-12-19）：明确 Loom v0.5、Warp v0.3 为新执行合同入口，旧 Schema 仅保留兼容读取。

- v0.1（2026-12-18）：新增模型部署、文本优先编排工作台、北大红视觉体系和 M6/Spark 联合开发阶段。
- v0.2（2026-12-18）：完成 PlanDraft/DeploymentPlan Rust 合同、确定性规划器和静态文本优先 Web 原型。真实 API、审批、Artifact Service 和双节点激活仍待后续阶段。
- v0.3（2026-12-18）：完成 ArtifactManifest 控制面验证切片，固定来源白名单、SHA-256、签名前缀、SBOM、许可证、租户和撤回负向门。隔离缓存和真实下载服务仍未实现。
- v0.4（2026-12-19）：完成 M6 本机 Ollama `qwen2.5:0.5b` 真实推理演示网关、localhost 绑定、PlanDraft 负向校验、核心原则注入和输出审计。真实生产 API、双节点 Provider 和持久化审计仍未实现。
- v0.5（2026-12-19）：新增 Cluster Operations 架构、Cluster/Node/Factory 运维视图、Runtime Image 与 Warp Profile 分层、C8-C12 服务化和 M6/Spark Provider 开发路线。
- v0.6（2026-12-19）：补充 Data Layer 标准对象的集群读模型、Estimate/Reservation 性能承诺、违约回退和同轨迹性能归因专项 C13。
- v0.8（2026-12-19）：增加 Loom 动态性能感知专项 C14，建立运行时窗口、联合视图和四路性能对照。
