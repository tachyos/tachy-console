# Tachy Console 架构设计

> 文内版本 **v0.24**（2026-12-24）。
> Console 面向集群运营与租户治理，负责组织部署验证和核算有效产出。下文为目标架构，当前实现和生产预检限制见 §8、§9。

## 0. 核心原则

**数据安全和性能两手都要抓，两手都要硬，数据安全和性能在我们的生态系统中永远都是第一位重要的。**

控制台只在控制和监督面工作。它不能成为 Token、Decode、GPU、KV 或数据传输热路径的同步依赖。它不能通过简单易用的界面降低安全边界，也不能因为模型控制方便而绕过确定性策略和人工审批。

### 0.1 为什么需要跨组件的运行视图

**D-E38**　数据安全与性能同为首要设计要求。数据安全与计算正确性是计算成立的前提。相对同类系统的竞争优势只能由同等约束下可复现的端到端性能和计算效率净收益证明。评审依据见 `tachy-ecosystem/docs/PERF_REVIEW_PRINCIPLES.md` §0.3。

一批请求的首 Token 延迟上升，原因可能是阶段排队、状态恢复变慢，或设备已经预留却迟迟没有可用数据。各组件单独报告健康，操作者仍不知道扩容、调整预取还是回滚更有效。Console 的设计目标是把同一任务的计划版本、实际执行路径、等待、资源占用和最终结果放在一条时间线上，让操作者能验证变更前后哪段等待实际缩短，并通过已有审批和命令接口撤回无效变更。

与配置完善的现有监控、发布和回滚流程比较。将只读关联、预检与受控变更分开验证，计入事件投影、查询、模型建议和误操作成本。缩短诊断时间只解释机制。评审应查明在相同故障窗口内能否更快恢复服务、减少合格产出损失或节省实际计算资源。逐租户核对尾延迟，详见[性能设计](PERFORMANCE.md)和[核心原则](CORE_PRINCIPLES.md)。

**开放边界（D-E39）**　Console 纳入开源生态，目标是让第三方提供管理适配器并复核运行结果。TachyKVBox、TachyFlash / TachyNode、TachyMemBox、TachyArray 是 Tachy Data Layer 的软硬件标准系统实现。产品接入通过公开接口展示获准的服务能力和状态，演示样例须使用可公开的数据。TachyKV、TachyFS、TachyVec 和 Braid 目前为闭源私有软件。对外只说明其产品形态、功能和公开标准接口，内部设计、实现细节与未公开材料不得随开源组件发布。

## 1. 组件边界

Console 服务入口遵循 [`PORTS.md`](PORTS.md) 和生态 `SERVICE_PORTS.md`，默认使用 `7311`。

GPU 集群运维能力的借鉴评审、落位和不采纳项见
[`GPUWORKS_INTEGRATION_REVIEW.md`](GPUWORKS_INTEGRATION_REVIEW.md)。Console
增加节点能力、Launch Spec、显存预估、外部占用、NodeAgent、诊断包和扩展包
管理视图，但不接管 Loom 的调度权威，也不把镜像或 GPU 句柄提升为跨仓执行
契约。模型、镜像和 Provider 扩展必须经过摘要、签名、兼容矩阵和撤回校验。

跨仓引用和计划边界遵循生态权威文档 `tachy-ecosystem/docs/CONTRACT_REFERENCE_AND_PLAN_BUNDLE_BRIDGE.md`。Console 展示并审计部署级 `InferPlan`、`BackendVariant`、`RuntimeProfile`、`LogicalPlan` 和 `PlanBundle` 的引用及证据，不把 `IncrementalPlan` 当作调度执行计划，也不复制数据层对象身份。签名和摘要规范化时，非推理 Warp Profile 的两个推理引用字段使用显式 `null`，省略字段只作为兼容输入。

按 D-E40，模型组合稳定的生产池优先使用常驻引擎。Console 通过受控命令下达变更，异步读取各层的执行回执和观测。下图表示运营视图覆盖的职责，业务流量不经过 Console。

```text
模型服务
Console       集群运营、租户治理、部署验证、有效产出
Loom          生产池与阶段准入           TachyAware   限定范围内选路
TachyInfer    模型语义与状态计划验证     Warp         原生节点管理、资源隔离与交接、Provider 生命周期
推理引擎      原生进程、兼容容器或受限执行环境
Tachy Data Layer
TachyOS Linux
裸金属节点
```

管理命令从 Console API 经策略和审批送达 Loom，涉及节点的动作再由 Warp 执行。Query API 读取物化视图。模型控制适配器只提交候选提议，审计记录分别关联审批、命令与执行事实。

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

### 1.1 Console CLI 与 tachy-control

集群管理 CLI 归属 Console，发布为 `tachyctl`。Web UI、`tachyctl` 和模型控制接口必须共享 Console 的 Query API、Command API、身份、租户范围、策略、审批、幂等、审计和 Evidence Bundle。CLI 不直接调用节点 Shell、Docker/Podman socket、Provider 私有接口或 Tachy Data Layer 热路径。

`tachy-control` 是数据语义控制面。它只导出拓扑、目录、热度、SLO、健康和环境能力事实，提供只读 gRPC、Prometheus 和 KV JOIN 入口。它不成为集群管理的写权威，也不替 Console 的身份、租户和人工审批。Console 增加 `ControlFactAdapter`，把这些事实按 `source_revision`、`observed_at`、`freshness`、`stale`、`partial` 和 `environment_epoch` 投影到 Cluster Registry 与 Read Model。

CLI 的写操作必须通过 Console Command API，且只有在生产身份、租户隔离、持久化幂等、Completion、fencing 和回滚闸门都通过后才开放。所有安全闸门通过前，CLI 预检必须阻止性能比较。

### 1.2 租户治理和执行分工

[多租户管理专题](MULTI_TENANCY.md)统一治理对象、操作者流程与 C36–C41 验收。一个租户可以拥有多个项目，每个项目可运营两类工厂。域与资源池通过单独的限时授权接入。全平台容量与租户私有视图分别授权。

| 层次 | 责任 | 接口边界 |
|---|---|---|
| 身份与成员 | Console 验证登录身份、机器受众、服务账号、成员与模型委托 | 从可信上下文解析主体链和范围，草稿与界面不能授权 |
| 变更与审计 | 在同一持久提交登记命令、版本化期望、审计意图与分发事件 | 执行前重验权限、审批、预期版本和期限。失败无分发。回滚发布更高修订 |
| 执行 | Loom 管分层额度和阶段，数据服务验访问与完成，Aware 限域选路，Warp 管激活、隔离与回收 | 各执行点本地核验，回执区分接收与生效。Console 不在逐 Token、KV 或设备访问上扣款或验权 |
| 监督与反馈 | 通过 Control、Guard 和执行回执形成分域读模型 | 区分原始事实、治理期望、拒绝与未确认。未确认的设备、容量和撤权不作已完成 |

初期在同一服务内分模块。租户、项目、数据域、用途和策略修订从草稿、不可变部署计划、工厂到每次执行全程可追查。查询、列表计数、导出和事件推送均先裁剪授权范围。禁止从同名计划 ID、节点注册租户或聚合数字推断归属。

### 1.3 以生产池为单位运营常驻服务

首要场景是负载持续、一个或少数热门模型长期驻留的 Token 生产池。按服务、模型修订与阶段查看所属 Cell、节点组和常驻实例。一个服务可跨多组预填充与解码节点，多个服务也可能同机分卡或在获准隔离条件下共享设备。平台模型目录、同时活跃的模型、驻留副本和当前获准接流量的实例分别统计。

原生集群借鉴 HPC 直接管理裸金属节点，计划以 Ubuntu LTS 为基础构建专用 TachyOS Linux。外部容器引擎与编排器均为可选。接入 Kubernetes、Slurm 等平台时，Console 按其授权范围显示实际可用资源和期限，超出外部配额的设备不能计入可调度容量。外层撤回分配时，分别记录停止准入、排空与归还确认。部署验证保留原生进程、容器或受限环境的实际路径及隔离证据。

| 运营决策 | 同一时间窗内要核对的事实 | 不能据此推断的结论 |
|---|---|---|
| 给哪个阶段扩容 | 按租户和阶段关联队列、批次、预填充算力、解码显存带宽、KV 恢复等待与端到端尾延迟 | GPU 计算单元空闲不代表显存容量、带宽或其他配套资源充足 |
| 是否调整节点分组或同机部署 | 比对 Warp 报告的驱动、CPU 与设备 NUMA 亲和性、RDMA 路径、NVMe 负载和隔离限制，关联跨组搬运与租户干扰 | 两个模型各自能运行不代表混部后都满足 SLO |
| 空闲容量能否转交 | 对照 Loom 租约、Warp 排空与回收回执、实际接手时间和接收方的完成结果 | 引擎内空闲的显存未必可供其他进程使用。释放账面额度也不能证明容量已被复用 |

这些关联用于提出变更建议。节点配置由 Warp 及其 NodeAgent 执行，跨节点份额与阶段调度归 Loom。Console 不直接改驱动、绑定设备、选择推理端点或管理常驻进程。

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
  → Warp 执行授权契约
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

High、Critical 均由提议者之外的两位不同人类独立批准。跨租户资源、权限变化、网络出口、Profile 撤回、高价值数据和不可逆外部副作用至少按 High 处理。模型与服务账号不能充当审批人。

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

### 4.3 常驻服务的部署与变更验证

以解码节点组更新驱动或后端变体为例，按[部署工作台](MODEL_DEPLOYMENT_AND_PLAN_WORKBENCH.md)记录四个环节。每一步保留期望修订、实际修订、来源、观察时间和证据引用。

1. **变更前。** 冻结目标池、受影响租户、旧修订的服务水平、候选计划与回滚条件。比对模型制品、推理双引用、运行时 ABI、布局、环境纪元和隔离策略。变更导致旧计划或兼容性证据失效时，先由 TachyInfer 重验相关计划，禁止沿用旧预检结论。
2. **验证候选。** 区分制品就绪、引擎预热、节点健康与可接流量。验证预填充到解码的状态交接、参考输出、取消回收和跨租户拒绝。按审批范围小流量试运行，核对每个受保护租户的质量、首 Token 延迟与生成间隔。缺少必要证据时停止扩大范围。
3. **确认生效。** 将命令接收、Loom 放行、Warp 实际激活、旧实例排空和新修订首次合格输出分列。混合修订期间按实际服务请求的实例归因，另记双份驻留、预热和等待开销。失联或缺回执标为未确认。
4. **回滚与复核。** 若校验失败或越过预登记的退化阈值，停止扩大发布。按现行授权和审批发布更高修订，重新核实目标环境与计划兼容性。上一版本仍可安全执行时才能恢复使用。以执行回执和持续达标的服务窗口确认恢复，禁止沿用旧审批、旧租约和旧路由决定。

## 5. 数据安全设计

- 人工用户、模型代理、服务账号和节点使用不同主体类型。
- 会话凭据和工具凭据使用短期、受众受限的令牌。
- 模型上下文只包含授权范围内的摘要和版本化引用。
- 长期密钥、GPU 指针、MR、QP、文件描述符和节点路径不得进入 UI、模型上下文或可迁移状态。
- 工具输出、检索内容和模型输出进入模型前必须脱敏并标记为不可信。
- 所有命令和审批使用追加式审计事件。
- 紧急停止使用独立安全通道，仍需记录主体、范围、理由和结果。
- 控制台不能直接连接 Docker socket、Podman socket、节点 Shell、Provider 或 GPU。
- 模型部署审批页必须显示租户、项目、数据域、批准人的可见范围、隔离等级与证据、计算正确性模式及缺证回退、TachyInfer `InferPlan`、`StateContract`、`BackendVariant`、所选推理框架、Provider revision、运行时 ABI、制品摘要、状态布局、Replay 条件和同轨迹性能证据。

## 6. 性能设计

- Query API 只读取物化视图。
- Command API 默认异步返回 `accepted`、`pending` 或 `rejected`。
- UI 使用批量、分页、摘要和背压。
- 模型 Worker 使用独立 CPU、内存、网络和请求预算。
- 模型调用只在 Run 准入、阶段切换、异常、迁移候选和人工确认边界发生。
- Console API、模型 Worker、审计导出和观测系统故障不阻塞已授权 Run。
- 所有控制台资源成本独立计量。

性能统计不能绕过安全正确性闸门。Console 必须先验证数据安全、权限、租户、计算正确性、版本、幂等、端口、纪元、fencing、Completion 和回滚，再允许比较 TTFT、TPOT、E2E、JCT、合格 Token、成功任务、Data-Ready Latency、GPU 空转、复制字节、恢复流量、预热时间、KV 命中、重算、回退、取消、能耗和写入磨损。缺失遥测使用 `unavailable`、`not_applicable`、`stale`、`partial` 或 `unknown`，不得填零。

### 6.1 生产池的有效产出与对照实验（待验证）

对同一批到达的请求，在预先划定的完整观察窗内，按根任务去重统计质量和时限均达标的实际输出 Token。除以窗口秒数得到交付速率，除以整池获配的 GPU 小时得到每卡时有效产出。卡时按实际分配随时间累加，包括预热、预留、空闲、排空和恢复。共享卡时在整池只计一次。异构设备分型号列示，跨配置另按等产出的总成本比较。拒绝、超时、失败和回退的消耗照计，草稿和影子请求不计产出。分租户列出各类请求的到达量与拒绝率，防止靠少接长请求改善比率。

沿用[性能设计](PERFORMANCE.md)的强基线与逐租户非退化判据。固定硬件、模型、精度、干扰、初始缓存、请求轨迹、故障时点、审批与告警要求。以调优后的监控、发布与回滚流程为对照，依次测只读接入、分别启用部署预检或跨层诊断、联合启用受控回滚。其他组件版本与优化保持一致，避免把引擎提速归给 Console。

- **注入解码组环境漂移。** 观察能否在接收流量前拦下失配实例，比较误拦次数、无效预热卡时、恢复时长和全窗少损失的合格产出。
- **制造 KV 恢复拥塞。** 保持 GPU 总量不变，对比已有处置与基于队列、传输及回执作出的调整。若定位更快但合格产出和资源消耗未改善，只记录运维时间变化。
- **延迟观测并中断 Console。** 验证陈旧证据不能放行变更，仍在授权和租约内的运行无需等待控制台。计入采集、投影、查询、审批等待、误判与回滚成本。单列诊断时间和实际恢复时间，禁止把同一段少损失的产出再次相加。

预登记主指标、非退化阈值与样本要求。若收益不确定、受保护租户退化或必要事实缺失，维持已验证路径，禁止按预测值放行或发布性能结论。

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

## TachyAware 运维视图

Console 只展示 TachyAware 的 RouteScope、候选集摘要、硬门结果、RouteDecision、ResidencyEvidence、Completion 引用、拒绝、回退、承诺违约和性能归因。它不重新计算路由，不保存第二套驻留索引，也不把路由器的预测显示为数据就绪事实。

Console 的高风险命令仍需经过身份、租户、版本、幂等、审批、环境纪元和 fencing 检查。路由审计不得记录原始提示词、密钥、GPU 指针或租户明文。UI、`tachyctl` 和模型控制接口共享同一 Query/Command API，均不能直接连接 TachyAware、Warp Provider、Docker/Podman socket 或节点 Shell。

性能比较必须先显示安全与正确性门状态，再比较 TTFT、TPOT、E2E、JCT、Data-Ready Latency、GPU 空转、复制字节、恢复流量、KV 命中、重算、回退、取消、能耗和写入磨损。

### RouteView 只读投影

Console service 的 `/v1/routing/routeviews` 只返回脱敏的 `RouteViewProjection`。 `state_class` 作为低敏状态身份原样投影，未知状态类只允许诊断展示并屏蔽 read/consume/release 动作。Console 仍不授予执行权限。
投影保留 route epoch、member epoch digest、source revision、observed time、
freshness、数据 owner、tier、decision、consistency、拒绝原因和动作权限，原始
object reference 只保留摘要。

投影的 authority 明确标记为 `reference-only`。Console 不解析 ring、不保存驻留
索引、不决定 fallback，也不把 `execution.evidence` 解释为执行授权。缺少或过期
的 RouteView 事实显示为 `unknown`、`partial` 或 `stale`，不能使用零值填充。
当前接口使用合成投影，正式数据源接入和跨仓回放仍是后续验收项。

`console-api::project_route_view` 是正式数据源接入时使用的脱敏适配函数。它
只输出 tenant 和 object 的摘要，并在快照过期时把 freshness、consistency 和
动作权限降为 stale/false。该函数不执行路由查询，也不把投影转换为授权。

`CONFLICTING` 快照同样关闭 read、consume 和 release 动作位，并保留冲突状态供
人工诊断。Console 不将冲突投影成 miss 或 fresh 命中。

## 9. 质量与多租户交付边界

数据 Completion、执行回执、独立质量判定和工具结果分别展示。合格产出依赖最终输出、SLO 与任务断言，拒绝、取消、重算和预取消耗仍计入用量。抽样结果不能登记为逐条成功。共享池同时显示租户额度、已占用、预留、尚可分配和失联待核销，不能从观测推导新授权。

7311 的参考接口尚未形成生产主体与持久租户链，7316 是本机演示。预检中的 `ok` 只反映接口响应，必须检查 `result`、全部适用项和 `performance_comparison_allowed`。当前明确阻断生产写入和性能判读。

## InferenceCellBundle 运维视图

Console 提供 Bundle registry、版本、签名、Provider、BackendVariant、RuntimeProfile、StateContract、StageGraph、CellBlueprint、CellActivation、环境能力、验证证据、排空和回滚状态的只读投影。它不能直接连接 Provider、GPU、Docker socket、KV 热路径或修改激活内的状态。

部署预检按契约、能力、租户、数据驻留、正确性、环境纪元、租约和 fencing 逐项给出阻断原因。UI 不添加模型名称分支，模型特化只来自已注册 Bundle 和各仓的验证结果。

## 消息传递规范接缝

Console 的公开 Query、Command、`tachyctl` 和审计出口继续使用 JSON。内部通过强类型 Control、Loom、Warp 和 Infer messages 获取 Bundle、Plan、Activation、RouteView、Completion 和 Evidence 的只读投影。大对象使用 BundleRef、PlanBundleRef、EvidenceRef 和分页读取，UI 不把 JSON gateway 变成推理执行依赖。

Console 不直接连接 Provider、GPU、Docker socket、KV 热路径或私有 RPC。消息中的 tenant scope、schema revision、freshness、stale、environment epoch 和 fencing 只用于审计和预检，不能由 UI 生成新的执行授权。

## 更改记录

- v0.24（2026-12-24）：接入消息传递规范，固定 JSON public gateway、内部强类型事实和 Console 不进入推理热路径的边界。

- v0.23（2026-12-24）：脱敏 RouteView 投影增加 schema v2 `state_class`，未知状态类保持只读诊断并屏蔽动作。

- v0.22（2026-12-24）：加入 Bundle registry、CellActivation 和契约化预检的只读运维视图，固定 Console 不进入推理热路径。

- v0.18（2026-12-21）：按 D-E40 增加常驻模型生产池的运营视图、节点与部署变更验证、有效产出核算和故障窗口对照实验。
- v0.21（2026-12-24）：对表 TachyKV `CONFLICTING` 语义，冲突投影关闭所有动作权限并保留诊断状态。
- v0.20（2026-12-24）：增加 `project_route_view` 脱敏适配，过期快照统一标记 stale 并关闭动作权限，保持 Console 只读。
- v0.19（2026-12-24）：加入脱敏 RouteView 只读投影边界和 `/v1/routing/routeviews` 参考接口，明确来源、新鲜度和执行权限限制。
- v0.17（2026-12-20）：按 D-E38、D-E39 说明跨组件运行视图、故障窗口内有效产出与产品公开边界。
- v0.16（2026-12-20）：明确租户治理、执行权威、独立质量与控制接口预检的真实边界。

- v0.15（2026-12-19）：增加 TachyAware RouteScope、RouteDecision、驻留证据和拒绝路径的只读运维视图，明确 Console 不进入路由热路径。

- v0.12（2026-12-19）：增加 Loom/Warp 类型化推理引用硬门的只读审计展示，Console 不复制引用解析权威，并显示旧 Schema 兼容读取状态。
- v0.14（2026-12-19）：确定 `tachyctl` 归属 Console，明确 `tachy-control` 只读事实适配边界，加入安全正确性闸门先于性能比较的控制规则。

- v0.3（2026-12-18）：加入 TachyInfer 计划、后端变体和框架证据审批展示。
- v0.4（2026-12-19）：增加集群运维视角、Cluster/Node/Factory 对象、Runtime Image 与 Warp Profile 分层和 NodeAgent 控制边界。
- v0.6（2026-12-19）：增加 Loom 动态性能感知视图和前馈承诺、反馈观测、预测估计、Completion 的分层展示原则。

- v0.1（2026-12-17）：建立 Tachy Console 的控制台、模型接口、人工监督、数据安全和性能旁路化设计。
- v0.2（2026-12-18）：加入模型部署工作流、制品校验、文本优先计划工作台、北大红视觉基线和 M6/Spark 联合开发边界。
