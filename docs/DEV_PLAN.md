# Tachy Console 与 Web 工作台开发计划

> 文内版本 **v0.31**（2026-12-24）。

## 0. 核心原则

**数据安全和性能两手都要抓，两手都要硬，数据安全和性能在我们的生态系统中永远都是第一位重要的。**

## 1. 开发策略

**近期新增功能和测试优先 Token 工厂。** 按 §8.4 的 4+2 集群优先级推进 C42–C47。平台演练现可从成本输入走到价格核账。下一步按 §8.3 先解释一次计算怎样准备、选择和交付，按 §8.2 并行接入真实来源，逐项核对演示和生产边界。Agent 保留接口、权限与副作用回归，专用新功能后置。§2–7 延续已排的依赖、验证和阻断条件。

跨仓契约桥接工作跟随生态 `BR1–BR6` 计划。Console 先实现引用的只读展示、迁移状态和证据关联，再提供命令操作。模型生成的配置不能绕过引用格式、租户边界、签名、环境纪元和人工审批。BR5 是 tachy-kv 数据层映射适配器，BR6 是性能与安全双门。Console 的引用展示必须遵循 Loom v0.5 与 Warp v0.3 的统一 Schema pattern，非推理 Profile 的引用在摘要视图中显示为显式 `null`，推理引用分别限制为 `tachy-infer:infer-plan` 和 `tachy-infer:backend-variant`。Loom/Warp 的 Rust 验证器拒绝旧 opaque 引用和错误属主 kind，Console 只展示验证结果，不自行重解释引用。v0.5/v0.3 是新执行契约入口，旧 Schema 只能用于兼容读取。

采用纵向切片。每个切片从计划输入、确定性校验、Loom 命令、Warp 执行到审计和回滚形成闭环，再扩大模型、节点和 UI 范围。控制台使用 Rust 服务端和 TypeScript Web UI。UI 框架首选 SvelteKit，最终选择以首个无障碍和性能门为准。

配置文件是任务编排的权威表示。说明手册和数据规范是模型生成计划时的受控上下文。可视化图和表单是配置的派生视图，不能产生绕过 Schema 和策略的隐式动作。

## 2. 阶段与出口条件

| 阶段 | 主要工作 | 出口条件 |
|---|---|---|
| C0 契约 | PlanDraft、ArtifactManifest、DeploymentPlan、EvidenceBundle Schema 与示例 | Schema 往返、未知字段拒绝、敏感字段扫描通过 |
| C1 规划器 | 文档引用、模型提议、确定性 Planner、资源干运行 | 同一输入得到同一计划摘要，陈旧版本和越权计划被拒绝 |
| C2 Artifact Service | 控制面已校验来源、摘要、签名、SBOM、许可、租户和撤回。固定测试包已接入本机隔离缓存、续传和失效处理。真实下载与分发待验 | 下载中断、摘要失败、撤回和缓存并发测试通过 |
| C3 M6 Provider | Metal/MLX/Core ML 能力探测、统一内存预算和本地模型部署 | 已完成 Warp 只读 Metal 能力探测。小模型启动、正确性、内存压力和回滚仍待 Provider 实现 |
| C4 Spark Provider | `/usr/local/cuda/bin/nvcc` 探测、CUDA/TensorRT Profile、Docker 适配器 | 已完成 Spark 只读 CUDA/架构探测。小模型启动、版本漂移拒绝和回滚仍待实机 Provider |
| C5 文本优先 UI | 已有 PlanDraft 编辑、校验和派生流程图，增加 18 个入口的本机操作与六种宽度的浏览器检查。独立审批和完整 Schema 诊断仍待接入 | 无拖拽依赖完成部署，键盘和屏幕阅读器门通过 |
| C6 联合流程 | 已完成本机 Ollama 小模型真实推理演示网关。PlanDraft 校验、核心原则注入、模型白名单和输出审计已可运行。M6 与 Spark 双节点下载、部署、测试、证据包和回滚仍待实现 | M6 与 Spark 双节点流程可重放，控制台失联不影响已授权运行 |
| C7 双模型案例 | EvidenceBundle、Spark 分析、M6 复核和人工批准工具执行 | 无敏感数据越界，质量、延迟、成本和安全证据齐全 |
| C8 集群运维控制面 | 已有合成拓扑、任务和工厂、失联、排空、重探测、配置灰度、回退和回执。NodeAgent RPC、运行时镜像、真实 Registry 与跨机发布仍待接入 | 本机多节点模拟器可观察、排空、重探测、发布 Profile、部署模型和回滚，所有命令可重放 |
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
| C29 模型仓库准入 | Hugging Face、ModelScope、自定义仓库的 allowlist、quarantine、manifest 和验证流程 | 外部仓库仅 dry-run。独立本机测试包可续传、撤回和回退，真实 Artifact Service 下载仍待实现 |
| C30 节点注册 CLI | `tachy-node-register.py` 能力探测、脱敏请求、TLS 约束和注册预览 | 本机完成，生产 mTLS、CSR 和证书签发仍待实现 |
| C31 Spark 能力基线 | 通过只读 SSH 记录 CUDA、GPU、驱动和架构 | 已记录 GB10、CUDA 13.0、驱动 580.159.03，尚未安装 NodeAgent |

## 3. 基础能力的实施依赖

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

## 7. C36–C41 多租户管理与质量监督

承接[多租户设计](MULTI_TENANCY.md)、[生态备忘录](https://github.com/tachyos/tachy-ecosystem/blob/main/docs/memo/20261220_001_INFERENCE_CORRECTNESS_AND_TENANCY/INFERENCE_CORRECTNESS_AND_TENANCY_MEMO.md)和[联合计划](https://github.com/tachyos/tachy-ecosystem/blob/main/docs/memo/20261216_001_AI_FACTORY_RUNTIME_ORCHESTRATION/JOINT_DEVELOPMENT_PLAN.md)。下表保留正式交付要求。本机已验子集见 §8。C36 参与 CT0。C37–C40 可用合成事实并行开发，CT1 数据与 CT2 执行事实齐备后进入 CT3。C41 做 CT3 拒绝和恢复演练，CT4 再由 C34 核验全链证据。仅 CT5 启用 C35 性能判读。

| 阶段 | 交付入口 | 验收与停止条件 |
|---|---|---|
| C36 身份与范围 | `console-contracts`、`console-api::compile_plan`、`console-policy` 接入人类、服务、模型和节点身份。冻结租户、项目、成员、隔离域、授权和部署意图字段 | CT-T04、05。两个租户同名草稿独立，换项目、错受众、旧授权、无可信范围、单改计划绑定均拒绝。旧计划隔离读，禁止自动补默认租户 |
| C37 授权查询 | `console-service`、`console-api::read_model`、`tachyctl`、Web 和模型工具共用授权。补 Provider、Completion、导出与订阅归属。实现范围切换和有界查询 | CT-T09。同名 ID、空项目、跨域深链接、聚合差分、分页游标、迟到事件、缓存、报表和下载均不得泄露。平台运维只得批准摘要 |
| C38 生命周期与策略 | 租户开通、成员与委托、版本化命令持久化、双人审批、分发、暂停和清除。支持配置差异、试算、撤回和受控恢复 | CT-T04、05、07、11。自批、同人重复、编辑后沿用批准、先执行后审计、断连误报生效与自动解冻均须失败。外部结果未知不自动重投 |
| C39 隔离和配额 | 展示数据域与共享策略、等级和清理证明，联动 Loom 分层额度、Warp、数据服务与 Control | CT-T01、03、06–08、12。跨公共边界块私有，旧缓冲不可复用，断连保留未知消耗。重复取消不多退，隔离不足不得静默降级 |
| C40 用量与质量 | 接入 Aware、Infer、Loom、Guard 受控事实。呈现两类工厂的输出证据、拒绝、工具回执、置信度和用量校正 | CT-T02、07、09、10。近邻召回不记作 KV 命中，未评估和抽样不计逐项合格，迟到评价不重发，范围外告警不展示 |
| C41 低风险上线与演练 | 两租户三项目、两 Cell，先只读，再在隔离测试环境演练受控写、回滚和故障对账。分版本验证旧端 | CT-T01–12。确认 Web、CLI、模型相同主体与授权下同判，展示覆盖率和缺项。未通过 C34 时保持生产写和性能比较关闭 |

每步交付版本、责任组件、适用范围、正反样例、操作录屏或请求轨迹、预期与实际判读、拒绝和回滚证据。平台值班、租户管理、项目操作与审批审计分别走查。新主张不可用本机演示数据、硬编码成功或预览回执代验。

## 8. Token 工厂的页面交付与验收

[多机服务联合计划](https://github.com/tachyos/tachy-ecosystem/blob/main/docs/CELL_SERVICE_DEVELOPMENT_PLAN.md) · CELL-09　见[本仓架构](ARCHITECTURE.md)。[两批验收与可复跑证据](https://github.com/tachyos/tachy-ecosystem/blob/main/docs/test/results/FACTORY_CONSOLE_20261222/README.md)覆盖本机样例。[操作指南](../tools/FACTORY_LAB.txt)说明启动、独立演练和原命令查询。

已在 8 节点、两个四机组和 100 个合成任务上验证任务双时间线、工厂阶段流量与项目时间格、失联重试、恢复和历史用量。可切换 16 节点布局。部署页逐步核对重探测、制品、配置和四条灰度结果。一次输出错误即停止启用。重启后仍能查回原回执，撤回不会改变修订。已覆盖移动布局、键盘和筛选返回。[第三轮验收](https://github.com/tachyos/tachy-ecosystem/blob/main/docs/test/results/CONSOLE_ARTIFACT_20261222/README.md)从模型仓库贯通推理模板、部署、撤回和审计。限定本机测试来源。

[第四轮验收](https://github.com/tachyos/tachy-ecosystem/blob/main/docs/test/results/CONSOLE_SOURCE_20261222/README.md)已在集群概览、计算节点、任务与工厂等页面分列本机演练快照和参考服务。顶栏「数据来源与时效」展示当前视角最近 12 次读取。演练投影满 60 秒、时钟异常或回执不连续时，需重新核对并重新预览。仍可查原命令，能读到未执行提议时可撤回。项目不展示平台探测。小模型回执独立读取，不给演练快照续期。

### 8.1 C42–C47 页面顺序与演练进度

**本机已可复核 C42–C46。** 从「Token 工厂 → Token 运营」或「用量分析 → 生产成本」进入。[第五、六轮记录](https://github.com/tachyos/tachy-ecosystem/blob/main/docs/test/results/CONSOLE_TOKEN_20261222/README.md)固定了合成输入、交叉审核、退化反例和两次独立检出。以下表格仍保留完整验收条件。

- C42–44 在 [Token 运营](../ui/token.js)与[交付和故障复盘](../ui/token_flow.js)核对成本、单请求、两条 R001 历史和无备用组。四机示例与八节点回放各有自己的时间窗。
- C45–46 在[成本分摊](../ui/token_allocation.js)与[价格核账](../ui/token_billing.js)核对权重缺失、预取未用、价格边界、退款与回款。演练计算由 Host 和 Console API 返回，页面、[只读 CLI](../crates/tachyctl/src/lab/token.rs) 与导出按同一份输入比对。
- [连续调度](../ui/token_stream.js)和[同量对照](../ui/token_batch.js)已可回看本机供给和中选组明细。保留原开工目标与导出作为 §8.3 回归。
- 后续按 §8.2 优先补 C33、C39–40 的来源，再接授权档案与审批。未取得生产依据时只列缺项。C47 继续等待真实设备授权、C34 和 CT4，不从合成数据推导性能收益。

按[运营工作台](TOKEN_FACTORY_OPERATIONS.md)与[生态核算样例](https://github.com/tachyos/tachy-ecosystem/blob/main/docs/TOKEN_FACTORY_ACCOUNTING.md)执行。C42 的演示与真实档案分开。C43 接入 C33 授权来源前保留演示或部分结果。新增页面全部使用服务端权威计算，浏览器负责编辑草案与解释结果。第一批可用本机确定性计算对照服务端，不构建两套口径。

| 编号 | 入口、依赖与建议写集 | 最小可验收结果 |
|---|---|---|
| C42 · P0 | 工厂 → 成本档案与基础试算。基于 C5、C13、C36–37 的作用域，涉及 `ui/factory.js`、`ui/analysis.js`、`console-contracts`、`console-api` | TF-01、02、05、09。新建租赁、自购与全包演示，切换价格和零产量。演示与生产独立，缺项显式，既有逻辑设备秒不直接折价 |
| C43 · P0 | 总览 → 单请求。用 C33、C39–40 的来源与用量，关联 `console-service`、`read_model/scoped.rs`、`ui/tasks.js` 和 `tachyctl` | TF-04、06、10。一个四机副本上的在线和批量请求可反查供数、计算、质量与时限。陈旧和缺证不算合格 |
| C44 · P0 | Cell 热力图 → 失联 → 重试 → 恢复。复用 C32、C36–41 和既有八节点演练 | TF-03、04、05、09、10。同一修订下，两个尝试的真实消耗各一次，业务结果一次。旧回执不能给新成员释放资源。租户切换、过期和刷新均复验 |
| C45 · P1 | 用量分析 → 成本变化 → 共享批次与复用。承接 C43–44，关联 C13、C14 的原始与估计证据 | TF-03、06、10、11。分摊可守恒，模拟、实际、未核分别显示。用同一笔钱从不同维度切换，合计不随筛选重复 |
| C46 · P1 | 价格方案 → 影响预览 → 对账。依 C42、C45，对正式写入复用 C38、C41 的提议与回执 | TF-01、07、08、09、11。支持混合采购和结算修订，按计价时点重放合同。未知成交只报试算。刷新及重复退款不增收支 |
| C47 · P2 | 调度分析 → 同窗对照 → 停用验证。真实设备与 Provider 独立验收，保留 C34、CT4 至 C35、CT5 的先后关系 | TF-12 及适用样例。逐租户看质量、尾延迟、资源和经营条件，未证收益保持原规则。缺实机前提时明示未测 |

每批从[手工脚本 §5](TOKEN_FACTORY_OPERATIONS.md)选择一条完整路径。先冻结输入和独立预期，再做逐项变异、组件对账、浏览器与 CLI 复验、旧版回归和独立检出。输出证据区分本机演示、带授权的真实观测与正式验收。

### 8.2 并行补齐的数据和控制能力

先选单个四机副本，从任务跳到绑定时的成员和代次。复现排队、供数、失联、换代与恢复，再汇总到工厂。设备采集、服务接收、浏览器读取分列计时。服务端口可达不足以证明设备在线。

先按 [集群运维 §3.7](CLUSTER_OPERATIONS_ARCHITECTURE.md)和[工作台交互 §3.3](COMMERCIAL_CONSOLE_UI_DESIGN.md)验收。新视图复用 `crates/console-api/src/read_model/scoped.rs` 与 `tenancy/` 的范围和审批逻辑。演示、只读真实来源与获准写入分开标识，未接通写端的动作给出原因。

| 次序 | 页面与接线 | 手工验收和自动化断言 |
|---|---|---|
| C33、C36–37 | 集群概览、计算节点、任务与工厂接带授权的 Control 快照和事件游标，显示阶段瓶颈、数据缺口、来源和最后可信时间 | 从服务追到 Run 再返回，时间窗和身份保持一致。断流、乱序、同名换代与空集分别可辨。换项目或重订阅使旧游标失效，过期数据不能确认动作 |
| C2、C29、C8 | 保留本机受控包与外部计划的不同标识，把真实验签、许可、续传、撤回和回退接到目标成员 | 逐项改变租户、来源、成员、摘要、许可代次或有效期。覆盖换钥、通知迟到、并发恢复和分发失败，逐成员记录结果。真实发布须按 C2 和 C8 再验 |
| C39–40 | 将工厂与任务的合成回执替换为实际成员和设备的占用、回收与质量证据 | 用首轮同一故障序列核对幸存组、未核销占用和最终产出。查询重启后可重建。分别核对逻辑归因、实际获配和去重忙时 |
| C32、C38、C41 | 审批与提议接独立身份、受控分发和按原命令查证，接回审计与回放。CLI 与 Web 共用预期和拒绝原因 | 先在隔离环境撤回一个成员，旧审批必失效。模拟回包丢失，刷新不重发。切换项目后旧标签页、导出与订阅无泄露 |

C34 核对真实拒绝和回滚证据后，C35 才可做性能判读。图表按实际获准范围对账，保留同源列表、键盘导航、文字状态和无数据解释。

### 8.3 从计算依赖查到合格交付（D-E42，分批验收）

由 CELL-09 的授权投影承接[架构 §1.7](ARCHITECTURE.md)。按[生态交付顺序](https://github.com/tachyos/tachy-ecosystem/blob/main/docs/CELL_SERVICE_DEVELOPMENT_PLAN.md)推进。后端工作与操作者可见的结果同批评审。原始数据留在属主侧，页面复用同一请求、观察窗和部署代次。

| 入口和次序 | 手动可验证的交互 | 边界与自动化检查 |
|---|---|---|
| P0 · C43 模型预览、任务 | 在完整路径与可选变体之间切换，点依赖图查看必算、可省、无需生成、可共享和私有状态，再查实际采用 | 只删下一步必读项必须被拒绝。对相交区间不重复计量。只有计划时不能显示实际节省 |
| P0 · C44 集群与推理实例 | 首层将原“副本组”显示为“推理实例”，保留 G1、G2。切换三种八卡布局，断开第八卡，按成员看接收、同步、消费与清理 | 模型、阶段和可用配对分别核对。缺成员、旧注册或末片未同步时解释原因。保留原字段、历史导出和检索，不用 Cell 或 Warp Bubble 代称 |
| P0 · C43、C44 同量对照 | 从 `#token?view=batch` 选一笔请求，对齐可开工、交接、解码可算和首词元。切换原目标与旁路目标，查看各自选择、候选与证明 | 复核[反例与平局](https://github.com/tachyos/tachy-ecosystem/blob/main/docs/memo/20261223_002_COMPUTE_BEFORE_SCHEDULING/README.md)。未知下界显示完整比较，切换只读对照不得触发实际重跑、预取或发布 |
| P1 · C45、C46 生产与成本 | 在同负载曲线上选择一档，比较单位时间合格交付、首词元、流式间隔、租户等待与完整成本，再点回实例与任务 | 用低负载、获益、反转和未测区间验证。演示估值显著标注，生产需用户确认或录入。缺质量、成本或适用条件不推荐 |
| P2 · C47 真实对照 | 显示受控对照的来源、已验证范围、停用与回退结果 | 沿用 §8.2 与原先验，缺真实输入或未获授权仅保留只读样例。外部复算不能充当本机实测 |

各页在宽屏铺满可用工作区，窄屏保留可读顺序、键盘访问、文字状态和同源明细。每批比较浏览器、CLI、读接口与导出，检查越权、晚到回复、刷新、过期和切项目。任一新增结果不能在 Console 解释时，保留该项待验。

### 8.4 当前交付和 4+2 集群的先后次序

1. 已在本机交付管理与演练入口隔离、同址交接、19 项共同业务导航、5 项管理工具、配置清单与用户输入成本。复核入口以[管理手册](CLUSTER_MANAGEMENT.md)为准。新功能继续同时验收实际页面、缺测、窄屏和演练隔离。
2. 首批现场只读对账。核实 32 个物理卡位与主机余量、六成员角色和环、并行配置和模型实际布局。对单个实例接入 vLLM 原生窗口和客户端基线，查队列与 TTFT，按原始窗口复核每卡输出与失败。单模型先通过，再比较全域。
3. 布局逐一验收。精确前缀候选与消费、质量和交付分开，展示首缺、回退和观察范围。由 Infer 和 Connector 证明支持后才测试复用，Warp 交接实际资源条件。Loom 仅消费预先核准的小集合。以同窗质量、TTFT、TPOT 和单位合格产出判断。
4. 补齐真实可信来源和操作。先连运营系统、持久化回执、身份与按项目授权，再开放受控提议、双人复核、执行与回滚。Agent 专用功能后置。演示数据永不填补上述来源。

### 8.5 本机已验与下一次联合核对

- [六机管理](CLUSTER_MANAGEMENT.md)已串联共享域与计算 Cell、成员分片、节点预算、部署阶段、逐 rank 原因以及原登记释放。首缺和恢复点可直达具体 rank。未接设备时保留清单和待补项。
- 一笔任务可分开看派发前记录、当下余量、实际读取、框架逐段执行和客户端交付。没有证据的项留空。同一目标并发预留超限时不能确认相关外部少算，读到的字节和原代核销仍保留。
- 下一次合流先接逐成员现场来源、获准的部署许可和原生 A0/A1，再按同一请求导入 Connector、Exec 与框架回执。按模型分别比较 TTFT 和持续输出，不从离线样本推断收益。正式操作仍受 C34、CT4、C35、CT5、C47 的原判据约束。

## 更改记录

- v0.31（2026-12-24）　把共享域、整组部署、派发、逐目标消费与同量实测的核对接回管理页面。
- v0.30（2026-12-23）　以完整侧栏和现场 TTFT、TPS 核验重排 C42–C47，区分本机交付与设备验收。
- v0.29（2026-12-23）　按 D-E42 把推理实例、依赖图、首词元对照和负载成本逐项落到 C43–C47。
- v0.28（2026-12-23）　更新工厂联合计划以及推理正确性与租户治理的链接。
- v0.27（2026-12-22）　记录 C42–C46 本机交付、代码入口和两轮独立验收，按真实来源、审批与实机先验继续排期。
- v0.26（2026-12-22）　安排 C42–C47 的交付、代码入口、依赖、TF 反例与真实来源并行验证。
- v0.25（2026-12-22）　登记来源面板、超时与重读、断连查账和项目隔离，细化四机副本的授权只读验收。

- v0.24（2026-12-22）　标明固定测试包接通范围，先交付集群、节点、任务与工厂的来源、时效和范围复核。

- v0.23（2026-12-22）　登记任务工厂与发布页已验范围，按模型仓库、实际来源、质量与审批排后续验收。

- v0.22（2026-12-22）　把任务时间线与工厂拓扑接到 C32–C41，安排百请求故障演练和跨入口验权。
- v0.21（2026-12-20）：增加 C36–C41，理清 C23 视图与开发编号，绑定 CT0–5 的跨仓验收。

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

## 9. CellReadinessSnapshot v1 消费约束

跨组件管理消息统一遵循生态中的 [CellReadinessSnapshot v1](https://github.com/tachyos/tachy-ecosystem/blob/main/docs/memo/20261223_003_RTX_6000D_TOKEN_FACTORY/MESSAGE_PROTOCOL_V1.md)。Console 只读消费该事实，不在页面中重新推算成员、实例、rank 或请求状态。

管理快照中的 `readiness` 使用同一代次和有效期，并透传 `scope`、`subject`、`domain`、`generation`、`observed_at_ms`、`expires_at_ms` 和 `source`。`source` 至少包含 `kind`、`revision`、`generation`、`observed_at_ms` 和 `expires_at_ms`。没有可信来源时，`source_revision` 使用 `unknown`，并带 `source_state=unknown`，不能借用历史修订。

`readiness.counts.planned_members` 表示配置清单中的成员数。`observed_members` 只统计有当前成员观测的成员。两者必须分开显示。缺少预算来源时原因保持 `unknown`。只有获得真实预算事实后，才允许使用 `budget_exceeded`。

页面、CLI 和下载应使用同一摘要。管理模式的 `synthetic=false`，执行授权和外部复用默认关闭。离线 fixture 只能由消息契约复跑，不能写入 `cluster-ops/obs/` 或演示数据库。
