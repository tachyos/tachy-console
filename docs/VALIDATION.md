# Tachy Console 验证计划

> 文内版本 **v0.5**（2026-12-23）。

## 核心原则

**数据安全和性能两手都要抓，两手都要硬，数据安全和性能在我们的生态系统中永远都是第一位重要的。**

## C0 契约

- ControlCommand、ControlProposal、ApprovalDecision、ModelAdvice 和 AuditEvent Schema 往返，并检查每个示例的必填字段
- 版本、幂等、过期和目标版本检查
- Query API 与 Command API 分离
- 默认提示词核心原则提醒存在且位于每个提示词开头

## C1 人工只读控制台

- Factory、Cell、Run、Warp Bubble、资源和事件视图
- 多租户读范围
- 脱敏和快照新鲜度
- Read Model 延迟和分页
- Console API 故障不影响 Loom 和 Warp

## C2 人工命令和审批

- 暂停、恢复、取消、重新排队、迁移和隔离
- 过期、撤销、重复和陈旧命令
- 双人审批
- 紧急停止
- 审批和执行确定性重放

## C3 模型只读和提议

- 只读工具范围
- 调用时授权
- 模型输入脱敏
- 提示注入和恶意工具描述
- 提议 Schema 和风险字段
- 模型 Worker 资源限额

## C4 监督和审计

- Proposed 到 Verified 状态机
- 人工批准、拒绝、撤销和过期
- ModelAdvice、HumanReview、LoomCommand 和 Warp 事实关联
- 不确定结果和补偿
- 审计不可删除和更正事件

## C5 生产门

- 高可用和故障切换
- 多租户和身份联邦
- WebAuthn 或等价强认证
- Console API 性能和背压
- 模型 Worker 隔离
- 控制台失联时已授权 Run 的持续和安全结束
- 与直接 Loom、没有模型 Worker 的 Console 和完整 Console 的对照

## C6 模型部署和文本优先工作台

- PlanDraft、ModelArtifactManifest、DeploymentPlan 和 EvidenceBundle Schema 往返及敏感字段扫描
- 人工输入和模型输入使用同一个 Planner、策略、审批、审计和回滚链
- 来源白名单、签名、摘要、许可证、SBOM、撤回和缓存隔离
- 下载中断、摘要漂移、节点失联、健康检查失败和激活失败的幂等恢复
- M6 原生 Provider 与 Spark CUDA Provider 的能力选择、资源预检查和版本漂移拒绝
- `/usr/local/cuda/bin/nvcc` 绝对路径探测和版本事实写入启动证据
- UI 在没有拖拽的情况下完成计划生成、模型部署、运行、测试和回滚
- 文本配置、表单、JSON Patch 和编排图保持可逆同步
- 北大红令牌、键盘访问、高对比度和屏幕阅读器验收

当前 `ui/` 是无构建依赖的本地原型，可从文本 PlanDraft 生成校验反馈和 Loom → TachyInfer → Warp 派生视图。它不代表已连接生产 API，也不允许浏览器直接触发节点副作用。

`docs/LOCAL_DEMO.md` 描述的本机演示网关已经真实调用 Ollama 的 `qwen2.5:0.5b`。验证包括健康检查、未知字段拒绝、核心原则注入、模型摘要、输出摘要、耗时和 `local_ollama_only` 执行范围。该验证不等同于真实 Warp Provider、GPU 内存生命周期、Spark 协同或生产性能验收。

## 必过原则

- 没有核心原则提醒的提示词不能发布。
- 没有目标版本和幂等键的命令不能执行。
- 没有调用时授权的模型工具不能调用。
- 没有人工审批的高风险动作不能执行。
- 控制台、模型 Worker 和观测故障时，仅在仍有效的本地权限、额度、租约和已获准路径内继续。缺少强制审计的变更不能分发。
- 所有性能结论必须同时记录安全事件、失败、拒绝和不确定副作用。
- ArtifactManifest 必须在计划编译前通过来源白名单、内容摘要、签名信任、SBOM、许可证、租户范围和撤回校验。控制面测试不得把校验切片写成已完成模型下载服务。
- 任何未经签名、摘要或能力验证的模型制品都不能激活。
- vLLM、SGLang、TensorRT-LLM、TGI 和 DeepSpeed-FastGen 只能作为经过 TachyInfer 契约验证的 Provider，不能由 UI 或模型直接选择后绕过 Loom 和 Warp 的准入。

## C36–C41 增量验收

沿用[联合计划 §11](https://github.com/tachyos/tachy-ecosystem/blob/main/docs/memo/20261216_001_AI_FACTORY_RUNTIME_ORCHESTRATION/JOINT_DEVELOPMENT_PLAN.md)的 CT-T01–12。两租户、三个项目使用同名对象与同一外部提交键，平台值班、租户管理员、项目操作员、审计员、服务账号和模型分别测试。对每个允许动作配一个仅改变授权范围、意图、时间或版本的拒绝样例。

| 环节 | 观察项 |
|---|---|
| C36–37 | 同一授权范围经 Web、CLI、模型工具只能取得本范围摘要。检查联表、计数、自动补全、旧游标、SSE、报表与导出交付，主动切换时旧结果零展示 |
| C38–39 | 双人审批、重放、成员降权、暂停、断连缩额和设备清理。检查实际分发、调用、退款和生效数，不能只看响应状态 |
| C40–41 | 受拒 Prefill、相似草稿、跨域缓存、未知工具回执、过期策略和失联后的恢复。核对消耗、待评、合格产出与原始事实分别可追查 |

C34 十一项先验条件须有独立证据，任何适用项缺证保持阻断。当前本机脚本只验证已接入的预览接口，详见[运行手册](VALIDATION_RUNBOOK.md)。

## 更改记录

- v0.5（2026-12-23）　更新工厂联合计划的链接。
- v0.4（2026-12-20）：增加两租户三项目的查询、审批、隔离、失联和结果结算验证矩阵。

- v0.3（2026-12-18）：加入 TachyInfer Provider 选择和推理框架准入验证门。
- v0.4（2026-12-18）：加入静态文本优先工作台、PlanDraft/DeploymentPlan 契约和 UI 不直连节点的验证门。

- v0.2（2026-12-18）：加入 C6 模型部署、Artifact Service、M6/Spark Provider、文本优先工作台和北大红视觉验收门。
- v0.1（2026-12-17）：建立 Console 的契约、人工审批、模型控制和生产验收路线。
