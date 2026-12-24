# Tachy Console 商业级控制台与运维工作台设计

> 文内版本 **v0.4**（2026-12-22）。

## 0. 设计原则

**数据安全和性能两手都要抓，两手都要硬，数据安全和性能在我们的生态系统中永远都是第一位重要的。**

Tachy Console 按成熟商业系统的标准设计。易用性、信息密度、视觉质量和操作效率都必须建立在数据身份、权限边界、计算正确性、审计完整性和性能隔离之上。

Console 是管理、监督和控制面。它不能进入 Token、Decode、GPU kernel、KV 传输或 Agent Tool 执行的同步热路径。页面可以实时显示由事件投影产生的状态摘要，不能让浏览器直接扫描设备、读取节点 Shell 或访问 Provider socket。

## 1. GPUWorks 借鉴结论

GPUWorks 的 Web UI 采用产品级控制台外壳，左侧导航分为概览、监控与分析、算力资源、模型、推理和管理，页面使用总览卡片、资源指标、列表筛选、详情抽屉、时间范围、调度分析、模型仓库和 AI Assistant。GPUWorks 文档还把模型仓库、推理模板、节点和部署结果放在一条运维路径中，并在调度页面展示资源占用、等待和外部占用语义。[GPUWorks Console Page Tour](https://gpuworks.readthedocs.io/release-26.12/en/reference/web-ui-tour/)

Tachy 采用以下思路

| GPUWorks 能力 | TachyConsole 落位 | Tachy 安全和性能约束 |
|---|---|---|
| Overview 平台态势 | Fleet Overview | 只显示带 `observed_at`、`source_revision`、`environment_epoch` 和 `freshness` 的投影 |
| Monitor Center | Loom、Warp、TachyInfer 和 Token/Agent Factory 监控 | 性能窗口、Data Layer 承诺、预测和 Completion 分开呈现 |
| Compute Nodes | Node、Device、Topology 和 NodeAgent 视图 | 出站 Agent、短期凭据、签名命令和幂等键 |
| GPU Devices | Metal、CUDA、统一内存和显存资源表 | 未知占用按不可调度处理，不能把缺失样本当成空闲 |
| Model Repository | Model Artifact Catalog | 摘要、签名、SBOM、许可证、来源和撤回状态先于激活 |
| Inference Templates | TachyInfer InferPlan、BackendVariant 和 Launch Spec | 推理引用必须使用共享类型化契约，不能由 UI 自行解析 |
| Deployment placement | Loom Placement Preview | Preview 只做 dry-run，不创建 Reservation、Lease 或 Warp Bubble |
| Scheduling Analysis | Loom Cell、Run、Quantum、Lease 和 Warp Factor | 硬约束优先，Warp Factor 只能排序，不能改变正确性 |
| AI Assistant | 受控模型查询和提议抽屉 | 模型只读或 proposal，不能直接批准、执行或扩大权限 |
| Storage and Networks | Tachy Data Layer、数据范围和出口策略视图 | 物理句柄、密钥、QP、MR 和节点私有路径不进入 UI |

GPUWorks 的部署页面强调模型、运行方案、节点范围和调度结果的连贯流程。[GPUWorks Deploy Models](https://gpuworks.readthedocs.io/stable/en/how-to/deploy-models/) Tachy 采用这种可解释流程，但部署最终必须经过 ArtifactManifest、TachyInfer、Loom、Warp 和人工审批的联合准入。

## 2. 全局信息架构

```text
Tachy Console
├── 概览
│   └── 集群概览
├── 监控与分析
│   ├── 监控中心
│   ├── 调度分析
│   └── 用量分析
├── 算力资源
│   ├── 计算节点
│   ├── 加速器资源
│   └── 存储与网络
├── 模型与推理
│   ├── 模型仓库
│   ├── 推理模板
│   └── 部署与 Warp Profile
├── Tachy 运行
│   ├── Token 工厂
│   │   ├── 运营总览与生产流程
│   │   ├── 生产成本分析（与用量分析共用）
│   │   └── 价格模拟、成本档案与对账（按权开放）
│   ├── Agent 工厂
│   ├── Loom Runs
│   └── Tachy Data Layer
└── 租户与治理
    ├── 租户与项目
    ├── 成员与委托
    ├── 资源与配额
    ├── 数据共享
    ├── 用量与质量
    ├── 审批与提议
    ├── 审计与回放
    └── 设置
```

### 2.1 全局外壳

- 顶部显示产品、集群、租户和项目范围、当前数据新鲜度、命令中心、受控 AI 助手、刷新和登录主体。
- 左侧导航固定分组顺序，分组顺序只有在主版本中变更，避免运维人员因升级失去位置记忆。
- 主内容区采用列表页、详情页、抽屉和时间线组合，不用重度拖拽作为主要交互。
- 对象页支持授权范围内搜索、筛选、分页、排序、时间范围和状态标签。可分享链接只保留公开的筛选项，访问者须重新核权。
- 详情抽屉显示对象版本、来源、事实时间、环境纪元、关联对象、风险、权限范围、证据和可用操作。
- 侧边 AI Assistant 使用当前页面上下文，但上下文只包含授权摘要和版本化引用。

### 2.2 概览

概览页提供五组内容

1. 平台态势，在线、离线、待接入、异常和维护对象。
2. 节点和部署统计，按状态分桶，未知状态单独显示。
3. GPU、Metal 和统一内存核心指标，包含采样时间和样本数。
4. Token Factory 的 Goodput、TTFT、TPOT、错误率和读模型延迟。
5. 需要关注事件，例如未知占用、环境纪元漂移、签名撤回、部署等待和审批等待。

卡片显示摘要，点击后进入对象列表或详情。页面不把“没有数据”显示成零，`null`、`unknown`、`stale` 和 `unobserved` 使用不同语义。

### 2.3 监控中心

监控中心提供集群、服务和实例三级视图

- 集群级别显示 Goodput、请求量、错误率、资源利用和读模型新鲜度。
- 服务级别显示部署、Factory、Provider、Replica、TTFT、TPOT、E2E、Completion 和失败分类。
- 实例级别显示 Warp Bubble、Activation、Quantum、fencing、Provider revision 和状态时间线。
- 统一时间范围支持预设和自定义窗口。自定义窗口不自动刷新，避免审计结果随时间漂移。
- 任何性能图必须显示模型、硬件、轨迹、质量、SLO、环境纪元和样本数。

### 2.4 算力资源

计算节点页面显示 NodeAgent 来源、版本、连接状态、能力快照、故障域、设备、驱动、运行时、环境纪元、外部占用和最近拒绝原因。

加速器页面显示每张设备或统一内存域的分配状态、健康状态、显存或统一内存、温度、功耗、利用率、采样时间和可调度原因。

以下状态必须分开

- `available`，通过健康、能力和占用门，可以进入候选。
- `allocated`，有有效的资源事实或 Lease。
- `unavailable`，策略或资源契约明确禁止。
- `unknown-occupancy`，占用事实缺失，禁止新激活。
- `stale`，快照过期，不能用于高风险命令。

存储与网络页面显示 Data Layer 数据范围、存储挂载、网络角色、出口策略、同步状态和诊断摘要。原始路径、长期凭据和网络密钥不显示。

### 2.5 模型与推理

模型仓库支持模型、Tokenizer、Engine、LoRA、Kernel Artifact 和 Runtime Image 的关联查看。每一项都显示不可变 digest、签名、SBOM、许可证、来源、撤回、兼容矩阵和租户范围。

推理模板页面显示

- `InferPlan` 版本和签名。
- `BackendVariant` 和推理框架适配器。
- StateContract、布局指纹、环境纪元和 Replay 条件。
- vLLM、SGLang、TensorRT-LLM、TGI、DeepSpeed-FastGen 和 M6 Metal/MLX 的验证状态。

部署与 Warp Profile 页面采用阶段流

```text
PlanDraft → Placement Preview → Stage Artifact → Canary → Health/Correctness → Approval → Activate → Verify → Rollback
```

每一阶段显示幂等键、目标版本、过期时间、输入摘要、输出摘要、拒绝原因和证据引用。`Stage` 和 `Activate` 必须是不同的事实。

### 2.6 Token Factory 与 Agent Factory

先交付 [Token 工厂运营工作台](TOKEN_FACTORY_OPERATIONS.md)。上述层次表达信息关系，使用现有工厂页签和用量分析路由。首屏依次展示合格交付、单位完整成本、已结算净额与差额，固定范围、数据来源和时间。两个金额未核实时保留缺项入口。切换演示与生产须更换配置和数据作用域。

Token Factory 视图显示 API、路由、Tokenizer、Prefill、Decode、KV Cache、Batch Scheduler、模型版本、队列、Goodput、TTFT、TPOT、失败、配额、SLO 和回滚。

Agent Factory 视图显示 AgentRun、Planner、Model Worker、Tool Gateway、沙箱、Session、Memory、StateContract、人工升级、外部副作用和 Completion。工具调用显示 Intent、授权范围、输入摘要、输出摘要、风险和人工批准状态。

两类工厂都按 `Factory → DeploymentPlan → Loom Run → Warp Bubble → Completion` 追踪，Console 不在业务热路径中同步等待模型或工具执行。

### 2.7 Data Layer

Data Layer 页面显示

```text
DataDemand → LogicalPlan → PlanBundle → TransferRequest → Completion
```

性能承诺作为可选、带环境纪元、布局指纹、校准引用、证据引用、签名和过期时间的信号展示。页面必须同时显示

- `DataPerformanceCommitment`
- Loom RuntimePerformanceWindow
- 预测估计
- 实际 Completion
- 违约事件和回退动作

这些事实不能合并为一个未经验证的“综合性能分数”。Reservation 失效只能进入拒绝、预定义回退或重规划，不能修改 Completion 的正确性语义。

### 2.8 审计与回放

审计页显示追加式事件、主体、租户、策略版本、目标版本、命令摘要、trace、run epoch、结果、偏差和更正事件。详情页支持从 `ModelAdvice → ControlProposal → HumanReview → LoomCommand → WarpActivation → Completion` 回放关联链。

审计导出默认是脱敏 Support Bundle。原始提示词、权重、密钥、文件句柄、DataObjectRef 物理地址和节点私有路径不会进入默认导出。

### 租户与治理工作台

1. 顶部常驻范围切换器，平台汇总明确标注“容量摘要”。切入项目时重建视图代次，清理旧助手会话、抽屉、草稿、通知和下载状态。旧查询、事件和浏览器后退均须重新鉴权，拒绝迟到数据。
2. 列表页铺满主区，左列显示名称与状态，中部并列额度、占用、待清算及合格产出，右列显示风险、策略生效覆盖和最后确认时间。窄屏优先保留范围、状态、风险和授权操作。容量图提供文字与表格，不用颜色独自编码风险。
3. 详情页以项目、工厂、资源、数据域、成员与委托、用量与审计为页签。配额调整同时呈现变更前后、保证份额、当前在用、受影响作业与回收时间。缺失和未授权分别在已获准页面内解释，不暴露他租户对象。
4. 模型提议提供可编辑文本与差异预览。修改后重算意图和审批。执行视图区分等待批准、已登记、部分生效、已确认、已撤回与回滚失败。高风险动作展示两名独立人类的确认进度，支持键盘复核和撤回。
5. 质量页并列数据 Completion、推理契约、合格 Token、成功任务、待评、抽样估计及工具不确定结果。精确 KV、候选召回、预取和草稿接受分别计数。C34 未通过时显示缺项，不绘制性能胜负。

操作者流程和配置示例见[多租户管理](MULTI_TENANCY.md)。这些是 C36–C41 的交付目标。

## 3. 交互与视觉系统

### 3.1 视觉层级

- 白色内容面、浅灰应用背景、细边框、适度圆角和高信息密度。
- 北大红用于品牌锚点、主操作、当前导航和关键引用状态。
- 绿色表示通过安全门的事实，琥珀色表示等待、未知或需要人工判断，红色表示拒绝、撤回或高风险。
- 颜色不承担唯一语义。所有状态同时显示文字和图标。
- 默认字体层级包含页面标题、区域标题、对象标题、摘要、辅助文本和等宽契约字段。
- 视图支持键盘、清晰焦点、屏幕阅读器标签和高对比度。

### 3.2 商业系统交互标准

- 列表页统一提供搜索、筛选、排序、分页、列显示和导出脱敏摘要。
- 详情抽屉不丢失列表上下文，返回时保留筛选和滚动位置。
- 高风险按钮显示影响范围、目标版本、策略版本、审批要求、回滚方式和有效期。
- 任何写操作都显示预览、差异、幂等键和确认结果。页面刷新不能改变命令语义。
- 请求失败显示稳定错误类别、trace、重试建议和是否可能有未知副作用。
- 无数据、无权限、未知、过期、加载中和服务失联必须使用不同空状态。
- AI Assistant 默认处于只读上下文。模型提议显示事实引用、置信度、风险、假设和待确认项。

### 3.3 两个入口共用同一观察窗（目标）

**从任务找原因。** 顶部显示根任务结论、最后确认时间和当前过滤范围。横向按时间排列，纵向按尝试分组，排队与准备两行共用刻度。用纹理表示重叠区间，只把阻塞执行的尾段标为额外等待。选中一个事件，在侧栏显示当时的服务组、决策依据、已核准回退和缺失回执。Agent 的工具等待与人工确认独立成行。

**从工厂看影响。** 上部按同一时间窗展示合格产出和服务余量，下部在物理拓扑与业务阶段流之间切换。节点图按部署成员围出整组，另标计算 Cell 和共享故障域。流量边标单位与方向，区分首次交付、恢复和废弃复制。选择一组即可过滤受影响的任务，返回时恢复原视口。局部快照明确标明覆盖范围，不能用图中节点数外推全场。

**统一交互。** 拖选时窗同时支持键盘和起止时间输入。图形与同源表格共用选中项，每条状态均有文字。窄屏先展示结果与阻塞原因，再按需打开分片细节。过期或合成快照保留查看入口，禁用真实变更并说明缺失的证据。验收脚本见[集群运维 §3.7](CLUSTER_OPERATIONS_ARCHITECTURE.md)。

### 3.4 从异常金额进入一次尝试（目标）

运营者在趋势上选择时段，按 Cell 热力图定位副本。成本瀑布图解释哪一类支出变化，点入后展开资源时间和费用行。流程图一次只用一种单位显示去向。点失败分支进入原尝试和重试对照，确认哪些消耗已保留、哪个结果被计量。返回时恢复选中桶、版本和焦点。

悬停的信息可以键盘访问，图形配文字和同源表格。窄屏优先显示范围、缺证、异常和当前结果。无权限时连占位数量、图例总数和下载链接也按授权裁剪。过期后保留可查历史并撤销旧预览。

## 4. 性能设计

- UI 只读取批量、分页、摘要化的 Read Model。
- 监控图使用下采样窗口和增量更新，不在浏览器拼接原始事件流。
- 查询、图表、审计和 AI 上下文分别设置预算和背压。
- 控制台、读模型投影和 AI Worker 不进入 Token、Decode、GPU 或 KV 热路径。
- 页面加载性能目标以同一浏览器、同一数据量和同一网络窗口测量，记录 p50、p95、p99、失败和拒绝。
- 任何性能宣称必须同时记录安全事件、未知状态、回退和审计开销。

## 5. 安全设计

- Query 和 Command 分离。浏览器不直接连接 Loom、Warp、NodeAgent、Docker、Podman、GPU 或 Data Layer 热路径。
- 每个页面请求绑定租户、主体、scope、时间窗口和脱敏策略。
- 每个对象显示 `as_of_version`、`as_of_time`、`freshness`、`source_revision` 和 `environment_epoch`。
- 旧版本、旧 epoch、过期快照、未知占用、签名撤回、能力漂移和租户不匹配都不能通过 UI 变成可执行候选。
- 模型不得绕过 Command API 直接执行、自批、增加权限、改变来源白名单或提供任意 URL、Shell 和私钥。显式委托限经策略验证的低风险可逆操作。
- 安全和性能检查结果进入追加式审计，不允许页面状态覆盖权威事件。

## 6. 本机实现状态

当前本机 Web demo 已完成以下可查看切片

- 商业级左侧导航和顶部控制台外壳。
- 集群概览、平台态势、资源指标、Token Factory Goodput 和最近事件。
- 监控中心、节点内存、服务表和 Goodput 图表。
- 计算节点、加速器资源、模型仓库、部署与 Profile、工厂、Loom Runs、Data Layer 和审计页面。
- 只读 AI Assistant 抽屉和受控模型建议入口。
- M6 候选 Placement Preview 和 Spark 未知占用安全阻断。
- API 读模型端点 `/api/overview`、`/api/monitor`、`/api/resources`、`/api/catalog`、`/api/factories`、`/api/runs`、`/api/data-layer`、`/api/audit`。

这些数据来自本机演示投影和四个控制面参考服务。它们不代表已经完成生产 NodeAgent、持久化 Read Model、身份联邦、mTLS、Command Store、真实 GPU 执行或跨节点部署。

## 7. 生产验收门

1. 多租户和主体只能看到授权对象，越权查询和命令均有稳定拒绝。
2. 列表和图表在大集群分页、下采样和增量更新下满足性能预算。
3. 任何命令都携带目标版本、幂等键、有效期、策略版本、环境纪元和回滚引用。
4. 重复命令不重复产生副作用，摘要冲突必须拒绝。
5. 未知占用、陈旧快照、能力漂移和撤回制品不会进入激活候选。
6. ModelAdvice、HumanReview、LoomCommand、WarpActivation 和 Completion 可以完整回放。
7. Console、模型 Worker、审计投影失联不阻塞已授权 Run。
8. UI、API 和导出包不泄漏原始密钥、GPU 句柄、物理地址、节点私有路径和未脱敏数据。
9. 性能报告同时包含正确性、失败、拒绝、不确定副作用、回退和控制面开销。

## 更改记录

- v0.4（2026-12-22）　在工厂与用量页串联生产总览、热力图、成本变化、损耗追踪和模拟。
- v0.3（2026-12-22）　定义任务与工厂联动视图、过期快照处理和无障碍验收。
- v0.2（2026-12-20）：增加租户与治理一级入口、范围切换、配额差异、审批和质量视图。
