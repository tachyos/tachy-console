# 模型部署与编排工作台设计

> 文内版本 **v0.4**（2026-12-23）。
> 设计定位：把模型制品获取、验证、部署、运行、测试和回滚纳入 Tachy Console 的统一任务流程。

## 0. 核心原则

**数据安全和性能两手都要抓，两手都要硬，数据安全和性能在我们的生态系统中永远都是第一位重要的。**

模型部署属于控制面和制品面。模型权重、Tokenizer、引擎、插件和运行配置进入 Warp 之前必须完成身份、来源、签名、摘要、许可证、能力、资源和质量验证。部署流程不能把控制台、模型规划器或下载服务放进逐 Token、逐 Decode 或 GPU kernel 热路径。

## 1. 设计结论

1. 模型、推理引擎和运行配置以不可变修订管理。一次部署永远绑定 `model_revision`、`artifact_manifest_digest`、`runtime_profile_revision` 和 `plan_revision`。
2. 人工用户可以在 Web UI 中直接输入需求。获得授权的大模型可以通过同一个版本化入口提交 `PlanDraft`。两者使用同一套 Schema、策略、校验、审批、审计和执行路径。
3. 大模型输出的是候选计划和配置文件。确定性 Planner 才能把配置转换成 Loom Run、Warp Profile、ModelInstance 和测试任务。
4. 模型下载由受控 Artifact Service 执行。来源使用域名白名单、签名和摘要固定，模型输出不能提供任意下载地址、命令或凭据。
5. Web UI 以说明手册、数据规范和文本配置为主要交互。可视化图、表单和资源预览由配置派生，人工可以通过表单调整，调整结果必须回写成可审阅的文本补丁。

## 2. 统一对象

以下为目标对象示意。当前预览类型只实现其中部分字段。CT0 先冻结语义与版本，C36–C41 的审批和回执按[租户管理设计](MULTI_TENANCY.md)接入。

### 2.1 PlanDraft

`PlanDraft` 是人工或模型提交的原始计划。它包含自然语言目标、引用的说明手册、结构化配置、事实引用、假设和主体信息。结构化配置经过 Schema 校验后才进入规划器。审计记录受控引用和必要摘要。原文仅按已授权的保留策略在受保护域内保存。主体和权限由服务端验证，不能由草稿自授。

```text
PlanDraft {
  draft_id
  tenant_id
  project_id
  requested_data_domains[]
  principal { type: human | model_agent, id, scopes[] }
  intent_text
  instruction_refs[]
  data_spec_refs[]
  orchestration_config
  model_revision_refs[]
  assumptions[]
  expected_version
  idempotency_key
  expires_at
  policy_revision
}
```

### 2.2 ModelArtifactManifest

模型制品清单描述权重分片、Tokenizer、配置、引擎插件、量化格式、架构版本、目标 Provider、签名、摘要、许可证和来源。清单本身也必须签名。

```text
ModelArtifactManifest {
  artifact_manifest_digest
  model_id
  model_revision
  files[] { uri_ref, sha256, size_bytes, media_type }
  tokenizer_ref
  architecture
  quantization
  supported_backends[]
  min_driver_and_runtime
  license_ref
  provenance_ref
  signature_ref
}
```

`uri_ref` 只引用已经登记的来源。真实下载地址、临时令牌和节点私有路径不进入 PlanDraft、浏览器状态或模型上下文。

### 2.3 DeploymentPlan

规划器根据 PlanDraft、节点能力、ArtifactManifest、策略和预算生成不可变 `DeploymentPlan`。

```text
DeploymentPlan {
  tenant_id
  project_id
  authorization_scope_ref
  policy_revision
  minimum_isolation
  inference_plan_ref
  backend_variant_ref
  plan_revision
  source_draft_digest
  artifact_manifest_digest
  target_nodes[]
  runtime_profile_revision
  rollout { mode, max_unavailable, canary_percent, rollback_policy }
  resource_contract { cpu, memory, unified_memory, storage, network }
  health_checks[]
  quality_tests[]
  approval_class
  expected_version
}
```

计划必须明确下载、校验、预热、启动、健康检查、质量测试、激活和回滚的顺序。模型输出不得直接成为 `DeploymentPlan`。

计划摘要覆盖租户、项目、目标池、数据范围、制品修订、推理双引用和风险。正确性契约从 `InferPlan` 的签名内容解析。审批时核对模型、精度、采样和输出策略。激活时再验证实际主体、策略代次和域授权。相同草稿 ID 不能跨项目或租户索引到其他计划。回滚重新签发并保留旧回执。

## 3. 端到端流程

```text
说明手册与数据规范
  → 人工或授权模型生成 PlanDraft
  → 版本、Schema、引用和安全扫描
  → 确定性 Planner 生成 DeploymentPlan
  → 资源干运行与容量租约预检查
  → Artifact Service 下载到隔离缓存
  → 签名、摘要、许可证、来源和 SBOM 校验
  → Warp Profile 与 Provider 能力匹配
  → Canary ModelInstance
  → 启动、健康、正确性和性能测试
  → 人工或策略批准激活
  → Loom 编排运行与测试
  → 记录 Completion、Usage、质量和审计事实
  → 保留上一修订并按计划回滚
```

每个阶段具有幂等键、过期时间、目标版本和可观测状态。失败进入明确的 `Rejected`、`Quarantined`、`Uncertain` 或 `RolledBack`，不把下载完成误报为部署成功。

## 4. 模型获取与部署安全

### 4.1 来源与供应链

- 来源通过 Artifact Registry 预登记，支持内部对象存储和受控外部镜像。
- 下载器只接受清单中的摘要和签名，使用临时最小权限凭据。
- 分片下载支持断点续传和并发校验。完整性校验在激活前再次执行。
- 制品缓存按租户、模型修订和摘要隔离，缓存淘汰不能删除仍被运行引用的制品。
- 许可证、来源、SBOM、漏洞扫描和撤回状态进入发布门。
- 容器镜像可以作为 Spark 的兼容分发格式，但模型身份仍由 ArtifactManifest 决定，镜像标签不能充当身份。

### 4.2 节点适配

M6 使用原生 Metal、MLX、Core ML 或经验证的 CPU 路径。模型部署器根据 `ProviderCapabilities` 选择可复现的后端，并把实际使用的 CPU、GPU、Neural Engine、统一内存和 Metal 事实写入启动报告。

Spark 使用原生 CUDA、TensorRT 或 TensorRT-LLM Provider。当前已探测到 Spark 的 CUDA 编译器位于 `/usr/local/cuda/bin/nvcc`，版本为 13.0.88。节点 Agent 必须在每次安装和启动时重新探测 `nvcc`、驱动、运行库、架构、Docker NVIDIA Runtime 和内存事实。`PATH` 中没有 `nvcc` 不能被当作 CUDA 不可用，探测器使用绝对路径并记录版本和文件摘要。

Docker/NVIDIA Runtime 作为 Spark 的兼容部署适配器。Warp 仍然拥有 Activation、租约、fencing、资源结算和回滚权威。控制台不连接 Docker socket，节点 Agent 通过受控的本地接口执行已签名的部署契约。

### 4.3 部署前读懂一次推理（D-E42，设计目标）

在部署预览中选择同一模型修订的完整参考路径和一个可选变体。沿有向依赖图查看保留步骤、允许省略的步骤与条件、无需生成的区间、只能私有使用的状态。点击阶段，列出首次消费、最后读者、目标成员、峰值、接收缓冲与回退代价。未知依赖按必需保留，缺证明不能启用相应优化。

以[推理实例](CLUSTER_OPERATIONS_ARCHITECTURE.md)为单位预览同池、实例内部切分或独立阶段配对。校准样本、价格假设和适用负载单列，允许切回参考路径核对差异。模型修订、布局、质量要求或成员变化后重验受影响条目。变体选择受 Infer 的成对引用和现有审批约束。界面不得生成新授权或把预测显示为实际节省。

## 5. 文档与数据规范驱动的工作台

### 5.1 交互布局

工作台采用三栏结构，默认白色背景和充足留白。

```text
左栏 说明手册、数据规范、模型目录和模板
中栏 PlanDraft 文本编辑器、Schema 提示、差异和假设
右栏 编排图、节点资源、风险、预计变更和测试结果
```

拖拽只用于查看和定位。任务节点的创建、排序和参数修改以文本配置和表单为主。图形编辑产生确定性的 JSON Patch，并在提交前显示完整差异。配置文件是唯一可导出、可审计和可重放的来源。

### 5.2 大模型生成

大模型获得的上下文由用户选择的说明手册、数据规范、节点能力摘要、已授权模型目录和历史模板组成。每一份上下文带版本和来源引用。模型必须输出结构化配置、事实引用、假设、未知项和风险等级。

模型可以直接提交 `PlanDraft`，但主体标记为 `model_agent`，权限范围、数据范围、有效期和审批等级由策略引擎确定。模型不能自行批准、扩大资源、改变来源白名单或绕过制品校验。

### 5.3 人工编辑与审阅

人工可以修改模型生成的文本、删除不必要的步骤、调整资源和测试参数。编辑器在本地完成语法和 Schema 检查，服务端再次执行安全和版本检查。提交页显示以下内容

- 原始需求和引用文档版本
- 模型版本、提示词版本和事实来源
- 配置差异和未解决假设
- 模型下载来源、摘要、签名和许可证
- 每个节点的资源、数据范围和网络出口
- 预计执行时间、容量影响和回滚路径
- 人工审批要求和双人审批原因

## 6. 北大红视觉体系

首版视觉令牌建议使用北大红作为主强调色，初始值为 `#8C1D40`。最终色值以项目采用的品牌规范为准，颜色令牌集中定义，避免页面散落硬编码。

```css
:root {
  --brand-pku-red: #8C1D40;
  --ink-strong: #171717;
  --ink-muted: #667085;
  --line-subtle: #E5E7EB;
  --surface: #FFFFFF;
  --surface-soft: #F8F9FB;
  --success: #087443;
  --warning: #A15C00;
  --danger: #B42318;
}
```

页面使用北大红表示主操作、选中状态和品牌锚点。危险状态使用独立的深红色，避免把普通品牌强调误读为错误。界面保留键盘操作、清晰焦点、文本状态和高对比度，不依赖颜色单独传达安全结论。

## 7. API 和执行边界

建议增加以下控制面端点

```text
GET  /v1/instruction-documents
GET  /v1/data-specifications
GET  /v1/model-catalog
POST /v1/plan-drafts
POST /v1/plan-drafts/{draft_id}/validate
POST /v1/plan-drafts/{draft_id}/compile
POST /v1/deployment-plans/{plan_revision}/dry-run
POST /v1/deployment-plans/{plan_revision}/stage
POST /v1/deployment-plans/{plan_revision}/approve
POST /v1/deployment-plans/{plan_revision}/activate
POST /v1/deployment-plans/{plan_revision}/rollback
GET  /v1/deployment-plans/{plan_revision}/evidence
```

`stage` 只下载和验证制品并进入隔离缓存。`activate` 才允许 ModelInstance 接收业务流量。High 与 Critical 激活、生产网络出口、公共制品发布和撤回必须由两名独立人类批准。禁止直接复用其他租户私有缓存。批准的只读制品在各自授权域分别物化，生效前再核验许可与可见性。

## 8. 首个联合案例

首个案例采用“本地代码与测试故障诊断”。M6 负责敏感日志的脱敏、结构化证据和本地快速复核。Spark 负责较大上下文的根因假设、修复候选和测试计划。M6 再执行 Schema、事实引用和安全策略复核。

传输对象只使用经过授权的 `EvidenceBundle`，包含摘要、文件指纹、错误分类和必要片段。原始凭据、密钥、未脱敏日志和任意 Shell 命令不会离开本地安全边界。测试执行先生成 `ToolIntent`，需要写文件、联网或改变仓库状态时进入人工审批。

## 9. 验收门

- 相同清单在 M6 和 Spark 上得到可解释的 Provider 选择和拒绝原因。
- 任意制品摘要、签名、许可证或能力不匹配都会在激活前阻止运行。
- 下载中断、校验失败、节点失联和激活后健康检查失败都能幂等恢复或回滚。
- 模型直接提交的计划和人工提交的计划使用相同的 Schema、策略和审计链。
- UI 的图形、表单和文本始终保持可逆同步，导出的文本可以在无 UI 环境中重放。
- 控制台、模型 Worker、Artifact Service 或审计投影故障不阻塞已授权的 Warp Bubble。
- 部署测试同时记录正确性、TTFT、TPOT、E2E、内存压力、复制字节、失败、拒绝和回滚。

## 10. 设备到场前的管理工作流

从“模型仓库”核对操作员提供的权重字节和本地配置索引，生成“推理模板”。在“计划工作台”按实例选择物理节点、卡号、引擎序号与 TP、PP。索引或登记值任一超出所选标称容量都提示复核。未超出只能说明通过总量初筛。再到“集群清单”检查完整下一代草稿并下载。应用清单后在“部署与 Profile”查看登记、按实例下载目标配置、核对真实引擎和 Connector 观测，或准备移除登记。见[操作与验收](CLUSTER_MANAGEMENT.md)。

演练模式保留受控来源、合成下载、发布、故障、回滚与本机模板。由管理版导出的目标配置不能作为这些演练动作的回执。实际下载、激活、租约和撤回等待生产身份及执行证据。

## 更改记录

- v0.4（2026-12-23）　区分真实模型登记、部署 Profile 和原有合成演练。
- v0.3（2026-12-23）　为 D-E42 增加执行变体依赖、接收条件与负载范围的部署预览设计。
- v0.2（2026-12-20）：将可信租户、项目、数据域和隔离约束纳入部署计划、复核与回滚。
