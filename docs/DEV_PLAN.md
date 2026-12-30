# Tachy Console 与 Web 工作台开发计划

> 文内版本 **v0.32**（2026-12-29）。

## 0A 联合调试引用

按 [TachyKV 联合调试主计划](../../tachy-kv/docs/test/TACHYCELL_BUNDLE_JOINT_DEBUG-protocol.md) 展示脱敏的 Bundle digest、签名层级、兼容矩阵、RouteView source revision 和 Completion 终局。来源未知或过期时保留原状态。过期等号、时间溢出、权限矛盾和隔离范围不明均不展示可执行动作。只读服务断开时不得自动切换到演示数据。未测 GPU 仍标 `unknown`。


## 0. 核心原则

**数据安全和性能两手都要抓，两手都要硬，数据安全和性能在我们的生态系统中永远都是第一位重要的。**

## 1. 开发策略

跨仓契约桥接工作跟随生态 `BR1–BR6` 计划。Console 先实现引用的只读展示、迁移状态和证据关联，再提供命令操作。模型生成的配置不能绕过引用格式、租户边界、签名、环境纪元和人工审批。BR5 是 tachy-kv 数据层映射适配器，BR6 是性能与安全双门。Console 的引用展示必须遵循 Loom v0.5 与 Warp v0.3 的统一 Schema pattern，非推理 Profile 的引用在摘要视图中显示为显式 `null`，推理引用分别限制为 `tachy-infer:infer-plan` 和 `tachy-infer:backend-variant`。Loom/Warp 的 Rust 验证器拒绝旧 opaque 引用和错误属主 kind，Console 只展示验证结果，不自行重解释引用。v0.5/v0.3 是新执行契约入口，旧 Schema 只能用于兼容读取。

采用纵向切片。每个切片从计划输入、确定性校验、Loom 命令、Warp 执行到审计和回滚形成闭环，再扩大模型、节点和 UI 范围。控制台使用 Rust 服务端和 TypeScript Web UI。UI 框架首选 SvelteKit，最终选择以首个无障碍和性能门为准。

配置文件是任务编排的权威表示。说明手册和数据规范是模型生成计划时的受控上下文。可视化图和表单是配置的派生视图，不能产生绕过 Schema 和策略的隐式动作。

## 2. 阶段与出口条件

| 阶段 | 主要工作 | 出口条件 |
|---|---|---|
| C0 契约 | PlanDraft、ArtifactManifest、DeploymentPlan、EvidenceBundle Schema 与示例 | Schema 往返、未知字段拒绝、敏感字段扫描通过 |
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
| C15 GPUWorks 借鉴 | NodeAgent、能力清单、Launch Spec Catalog、Placement Preview、外部占用和调试包 | 只读快照、签名证据、过期拒绝、显存估算可解释且不授予资源 |
| C16 扩展包治理 | Provider、Runtime、Model 扩展包的签名、兼容矩阵、冲突拒绝、原子回滚 | 未签名包、版本冲突和撤回包全部硬失败 |
| C17 调度共存 | Kubernetes、Slurm、主机进程占用适配器和保守失联策略 | 外部占用不可伪造为 Tachy lease，未知占用禁止新激活 |
| C18 目录与部署 | Model Artifact、NativePackage、Runtime Image、Warp Profile 的关系和编译器 | Launch Spec 只编译为 DeploymentPlan，不产生 Shell 或 runtime socket 操作 |
| C19 生产视图 | Cluster/Node/Device/Factory/Run/Provider/Data Layer/Audit 页面 | 大集群分页、租户隔离、增量投影和敏感字段默认脱敏 |
| C20 Console E2E | Console API、Loom、Warp、TachyInfer、KV adapter 的真实本地服务联调 | 重复命令、旧 epoch、半完成部署、服务重启和控制面断连均有可重放结果 |
| C21 性能安全双门 | Preview 与真实激活的同轨迹对照、控制面开销和安全负向测试 | 控制面不得进入 Token/KV 热路径，任何性能结论带样本、硬件和安全证据 |
| C22 端口与服务入口 | 7311/7312/7313/7315 端口契约、健康检查、JSON 请求校验和本机进程服务 | 端口号不含数字 4，旧引用和缺失字段返回明确 4xx，服务只监听控制面 |
| C23 商业级 Console UI | GPUWorks 风格全局外壳、Fleet、Monitor、Compute、Models、Inference、Factories、Data Layer、Audit 和受控 AI Assistant | 页面具备列表、筛选、状态、详情层级和安全空状态，所有性能事实与安全事实可追溯 |
| C24 Read Model 扩展 | monitor、resources、factories、data-layer、audit 的本机投影接口 | UI 不访问热路径，未知、陈旧、未观测和无权限状态分离显示 |
| C25 Command UX | 预览、差异、幂等键、目标版本、审批和回滚的统一命令体验 | 未接入 NodeAgent、身份和持久化命令账本前，写操作保持安全禁用 |
| C26 商业化验收 | 多租户、分页、可访问性、错误恢复、审计回放和性能预算 | 生产级身份、命令、审计和大规模数据门通过 |
| C32 `tachyctl` CLI | Console Query/Command 的 Rust CLI，先只读和安全预检，再开放受审批写命令 | CLI 与 Web、模型共享 API 和审计链；身份、租户、幂等、Completion、回滚未通过时写命令保持禁用 |
| C33 `tachy-control` 事实适配 | gRPC/Prometheus 事实拉取、source revision、freshness、stale、partial、environment epoch 投影到 Console Read Model | CLI、Web、模型看到同一份带来源和时效的事实；控制面失联不进入 Token/KV 热路径 |
| C34 安全正确性闸门 | 数据安全、权限、租户、正确性、版本、幂等、端口、纪元、fencing、Completion、回滚的统一证据包 | 任一硬闸门失败时 `performance_comparison_allowed=false`，性能实验不能启动 |
| C35 性能统计 | 从 Loom、Warp、TachyInfer、Data Layer、NodeAgent 和存储适配器异步投影性能窗口 | 先过 C34，再比较 TTFT、TPOT、E2E、JCT、Goodput、数据等待、复制、恢复、KV、回退、取消、能耗和写入磨损 |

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

### C27–C31 本轮增量

| 任务 | 产出 | 当前状态 |
|---|---|---|
| C27 响应式控制台 | 主可视化区铺满可用空间，数据层流程、存储卡片和适配器契约视图 | 本地完成，待无障碍和大规模分页门 |
| C28 存储适配器视图 | TachyKV、TachyFS、Mooncake、LMCache、Lustre 的标准对象映射和能力状态 | 本地只读投影完成，第三方后端仍为计划适配器 |
| C29 模型仓库准入 | Hugging Face、ModelScope、自定义仓库的 allowlist、quarantine、manifest 和验证流程 | dry-run 接口完成，真实 Artifact Service 下载仍待实现 |
| C30 节点注册 CLI | `tachy-node-register.py` 能力探测、脱敏请求、TLS 约束和注册预览 | 本机完成，生产 mTLS、CSR 和证书签发仍待实现 |
| C31 Spark 能力基线 | 通过只读 SSH 记录 CUDA、GPU、驱动和架构 | 已记录 GB10、CUDA 13.0、驱动 580.159.03，尚未安装 NodeAgent |

## 3. 实施顺序

1. 先完成 C0 和 C1，固定配置身份、版本和审计边界。
2. 再完成 C2，所有后续模型部署只能使用 Artifact Service。
3. C3 与 C4 并行开发，Provider 通过相同的 Warp 契约接入。
4. C5 使用模拟的 Read Model 和 Command API 与后端并行开发。
5. C6 只在两个 Provider 的最小启动、取消、恢复和回滚门通过后开展。
6. C7 采用脱敏故障诊断案例，暂不开放生产写操作和任意联网工具。
7. C8 先实现本机 Cluster Registry、NodeAgent mock 和持久化前的事件投影，再接真实 Loom/Warp/TachyInfer RPC。
8. C9 使用 localhost HTTP/gRPC 与进程级故障注入，契约不因本机部署方式而改变。
9. C10 优先完成 M6 Metal/MLX Provider。C11 使用 Spark 只读事实快照作为准入，真实变更通过人工确认。
10. C12 最后开放工厂级写操作，先完成只读、dry-run、Canary 和回滚，再允许生产激活。
11. C13 先完成数据层承诺读模型和 Loom 证据关联，再开放 Reservation 可行性门。Estimate 和 Reservation 都必须保留无承诺回退，对照实验未完成前不得写入性能提升宣传。
12. C32 先交付只读 `tachyctl`，命令仅访问 Console Query API。`verify preflight` 必须在身份、租户、幂等、Completion 和回滚未接入时明确返回 blocked。
13. C33 接入 `tachy-control` 只读事实，Console 只保存带来源和新鲜度的物化投影，不让 CLI 或 UI 直接绕过 Console 访问 gRPC。
14. C34 生成安全正确性 Evidence Bundle。C35 只能消费 C34 的通过结果，不能使用静态演示数据替代真实来源。

## 4. 每阶段通用门

- 数据范围、主体、租户、版本、过期时间和幂等键可审计。
- 下载、部署、运行和测试均有确定性失败分类和回滚路径。
- 性能测量包括安全拒绝、内存压力、复制字节、热路径影响和控制面开销。
- 模型建议只生成结构化候选，不能生成 Shell、Docker CLI、私钥或任意 URL。
- 高风险激活和外部副作用保留人工审批，High、Critical 强制两名独立人类批准。
- 每个阶段至少提供一次负向测试，证明错误计算和越权动作无法被性能路径绕过。

## 5. 当前节点事实

本机 M6 采用原生 Apple Provider 开发。Spark `222.29.100.59` 作为 CUDA Provider 开发节点，当前探测到 `aarch64`、`/usr/local/cuda/bin/nvcc`、CUDA 13.0.88、Docker 29.2.1、cgroup v2 和 NVIDIA Container Runtime。版本与驱动发生变化时必须重新生成能力快照，不以本表替代节点证明。

## 6. C23 工作台的 TachyAware 运维视图

接入 RouteScope、候选集摘要、硬门结果、RouteDecision、ResidencyEvidence、Completion、拒绝、回退和性能归因。只读投影带新鲜度和来源，Console 命令继续经过租户、审批、幂等、纪元和 fencing 闸门。

当前参考切片在 `console-api::read_model` 增加脱敏的 `RouteViewProjection`，并由
Console service 暴露只读 `/v1/routing/routeviews`。投影包含 route epoch、
member epoch digest、source revision、freshness、数据 owner、tier、decision、
consistency、拒绝原因和动作权限。原始 object reference 只保留摘要，投影标记
`authority=reference-only`，不授予执行权，也不进入 Token 或 Decode 热路径。
正式 RouteView 数据源接入前，演示投影必须继续标为 reference-only，不能作为
生产 TachyKV 路由事实。

正式数据源接入使用 `console-api::project_route_view` 统一完成摘要化和 freshness
降权。过期快照的动作权限自动关闭，Console 仍然只做查询与审计投影。

## 7. C36–C41 多租户管理与质量监督

承接[多租户设计](MULTI_TENANCY.md)、[生态备忘录](https://github.com/tachyos/tachy-ecosystem/blob/main/docs/memo/INFERENCE_CORRECTNESS_AND_TENANCY/INFERENCE_CORRECTNESS_AND_TENANCY_MEMO.md)和[联合计划](https://github.com/tachyos/tachy-ecosystem/blob/main/docs/memo/AI_FACTORY_RUNTIME_ORCHESTRATION/JOINT_DEVELOPMENT_PLAN.md)。以下为待交付工作。C36 参与 CT0。C37–C40 可用合成事实并行开发，CT1 数据与 CT2 执行事实齐备后进入 CT3。C41 做 CT3 拒绝和恢复演练，CT4 再由 C34 核验全链证据。仅 CT5 启用 C35 性能判读。

| 阶段 | 交付入口 | 验收与停止条件 |
|---|---|---|
| C36 身份与范围 | `console-contracts`、`console-api::compile_plan`、`console-policy` 接入人类、服务、模型和节点身份。冻结租户、项目、成员、隔离域、授权和部署意图字段 | CT-T04、05。两个租户同名草稿独立，换项目、错受众、旧授权、无可信范围、单改计划绑定均拒绝。旧计划隔离读，禁止自动补默认租户 |
| C37 授权查询 | `console-service`、`console-api::read_model`、`tachyctl`、Web 和模型工具共用授权。补 Provider、Completion、导出与订阅归属。实现范围切换和有界查询 | CT-T09。同名 ID、空项目、跨域深链接、聚合差分、分页游标、迟到事件、缓存、报表和下载均不得泄露。平台运维只得批准摘要 |
| C38 生命周期与策略 | 租户开通、成员与委托、版本化命令持久化、双人审批、分发、暂停和清除。支持配置差异、试算、撤回和受控恢复 | CT-T04、05、07、11。自批、同人重复、编辑后沿用批准、先执行后审计、断连误报生效与自动解冻均须失败。外部结果未知不自动重投 |
| C39 隔离和配额 | 展示数据域与共享策略、等级和清理证明，联动 Loom 分层额度、Warp、数据服务与 Control | CT-T01、03、06–08、12。跨公共边界块私有，旧缓冲不可复用，断连保留未知消耗。重复取消不多退，隔离不足不得静默降级 |
| C40 用量与质量 | 接入 Aware、Infer、Loom、Guard 受控事实。呈现两类工厂的输出证据、拒绝、工具回执、置信度和用量校正 | CT-T02、07、09、10。近邻召回不记作 KV 命中，未评估和抽样不计逐项合格，迟到评价不重发，范围外告警不展示 |
| C41 低风险上线与演练 | 两租户三项目、两 Cell，先只读，再在隔离测试环境演练受控写、回滚和故障对账。分版本验证旧端 | CT-T01–12。确认 Web、CLI、模型相同主体与授权下同判，展示覆盖率和缺项。未通过 C34 时保持生产写和性能比较关闭 |

每步交付版本、责任组件、适用范围、正反样例、操作录屏或请求轨迹、预期与实际判读、拒绝和回滚证据。平台值班、租户管理、项目操作与审批审计分别走查。新主张不可用本机演示数据、硬编码成功或预览回执代验。

- v0.23（2026-12-28）：引用 TachyKV 六执行节点加管理节点联合调试主计划，固定 Hub/RouteView/Completion 只读脱敏投影和无执行授权边界。

## 更改记录

- v0.32（2026-12-29） 过期、权限组合不完整或作用域不明时隐藏动作，保留来源与只读边界。

- v0.21（2026-12-20）：增加 C36–C41，理清 C23 视图与开发编号，绑定 CT0–5 的跨仓验收。
- v0.23（2026-12-24）：增加 `project_route_view` 脱敏适配和 stale 权限降级规则，保持 Console 只读。
- v0.22（2026-12-24）：加入脱敏 RouteView 只读投影和 `/v1/routing/routeviews` 参考接口，明确 source、freshness 和执行权限边界。

- v0.20（2026-12-19）：增加只读安全审计投影和 `tachyctl audit list`，明确 reference-only、无状态写入、无 mTLS 和非热路径边界。
- v0.19（2026-12-19）：增加 TachyAware 路由证据只读投影和安全正确性优先的性能比较门。

- v0.14（2026-12-19）：明确 Loom v0.5、Warp v0.3 为新执行契约入口，旧 Schema 仅保留兼容读取。

- v0.1（2026-12-18）：新增模型部署、文本优先编排工作台、北大红视觉体系和 M6/Spark 联合开发阶段。
- v0.2（2026-12-18）：完成 PlanDraft/DeploymentPlan Rust 契约、确定性规划器和静态文本优先 Web 原型。真实 API、审批、Artifact Service 和双节点激活仍待后续阶段。
- v0.3（2026-12-18）：完成 ArtifactManifest 控制面验证切片，固定来源白名单、SHA-256、签名前缀、SBOM、许可证、租户和撤回负向门。隔离缓存和真实下载服务仍未实现。
- v0.4（2026-12-19）：完成 M6 本机 Ollama `qwen2.5:0.5b` 真实推理演示网关、localhost 绑定、PlanDraft 负向校验、核心原则注入和输出审计。真实生产 API、双节点 Provider 和持久化审计仍未实现。
- v0.5（2026-12-19）：新增 Cluster Operations 架构、Cluster/Node/Factory 运维视图、Runtime Image 与 Warp Profile 分层、C8-C12 服务化和 M6/Spark Provider 开发路线。
- v0.6（2026-12-19）：补充 Data Layer 标准对象的集群读模型、Estimate/Reservation 性能承诺、违约回退和同轨迹性能归因专项 C13。
- v0.8（2026-12-19）：增加 Loom 动态性能感知专项 C14，建立运行时窗口、联合视图和四路性能对照。
- v0.15（2026-12-19）：加入 GPUWorks 借鉴评审和 C15-C21。明确 Launch Spec、Placement Preview、NodeAgent、外部调度共存、签名扩展包和 Console E2E 边界。
- v0.16（2026-12-19）：增加 C22 端口与服务入口，统一 Console 7311、Loom 7312、Warp 7313、TachyInfer 7315，并把本机参考服务接入真实 JSON 请求校验。
- v0.17（2026-12-19）：升级为商业级 Console UI 信息架构，增加 GPUWorks 风格全局导航、监控中心、算力资源、模型仓库、工厂、Data Layer、审计和受控 AI Assistant，并扩展本机只读 Read Model。
- v0.18（2026-12-19）：确定 Console 归属 `tachyctl`，增加 `tachy-control` 事实适配、统一安全正确性闸门和性能比较阻断规则。
