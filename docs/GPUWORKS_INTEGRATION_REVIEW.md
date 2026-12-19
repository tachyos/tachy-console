# GPUWorks 借鉴评审与 TachyConsole 设计升级

> 版本 v0.1（2026-12-19）。

**数据安全和性能两手都要抓，两手都要硬，数据安全和性能在我们的生态系统中永远都是第一位重要的。**

## 1. 评审结论

GPUWorks 的公开设计把轻量级 MaaS 控制面、异构 GPU 资源、模型目录、节点
连接、Kubernetes 共存、WebSocket Agent、模型显存估算、共享、扩缩容和
OpenAI 兼容网关放在一套可运维的产品视图中。这些能力适合借鉴到
TachyConsole 的**集群运维和只读控制面**。

Tachy 不直接复制 GPUWorks 的调度或容器语义。Loom 仍是任务调度和策略
权威，Warp 是 Profile、激活、资源围栏和 Provider 生命周期权威，TachyInfer
是 InferPlan 与后端适配权威，Tachy Data Layer 是 DataObjectRef、DataLease、
PlanBundle 和 Completion 的权威。Console 只提交版本化命令并展示证据。

## 2. 借鉴功能与落位

| GPUWorks 思路 | TachyConsole 功能 | 安全与性能约束 |
|---|---|---|
| 节点连接、升级、卸载和 doctor | NodeAgent 生命周期、能力快照、排空、诊断包 | Agent 出站连接优先，短期令牌和轮换，命令必须带 epoch 与幂等键 |
| 异构 GPU 清单 | Node/Device/Topology/Memory Read Model | 只读快照带采样时间和证据引用，不把显存总量当作可用租约 |
| 模型目录与加速器支持矩阵 | Launch Spec Catalog | 模型摘要、权重版本、镜像或 NativePackage、引擎参数、Profile 和证据全部钉扎 |
| 启动前显存估算 | Placement Preview / dry-run | 可解释的估算和拒绝原因，估算不等同于预约，最终由 Loom/Warp 再校验 |
| Kubernetes/Slurm/主机共存 | External Occupancy Adapter | 外部占用只作为事实输入，必须与 ResourceLease 和 fencing 一起判断，绝不把“没有 Pod”当成空闲 |
| dGPU 共享和睡眠唤醒 | Capability Matrix 中的 sharing/suspend 能力 | 按设备、驱动和 Provider 声明，不能由 UI 强制打开 |
| 多副本、TP/PP/PD 扩展 | Factory DeploymentPlan 的拓扑预览 | 拓扑是计划输入，执行必须生成 Loom Run 和 Warp Profile 证据 |
| OpenAI 兼容网关 | Console Edge 可选适配器 | 不进入 Loom 或 KV 热路径，租户、配额、审计和出口策略先于转发 |
| 签名插件、冲突拒绝、回滚 | Provider/Runtime/Model Extension Registry | 只允许签名包、兼容矩阵和原子回滚，禁止模型输出直接安装插件 |
| support bundle 与 CLI 诊断 | 脱敏 Support Bundle | 默认删除提示词、权重、密钥和原始 DataObjectRef，保留摘要、版本和时间线 |

## 3. Console 领域模型

```text
Cluster
 ├─ Site / Zone / Cell
 │   ├─ NodeAgent ─ Device ─ Topology ─ ExternalOccupancy
 │   └─ ProviderCapabilities ─ RuntimeProfile
 ├─ ArtifactCatalog ─ LaunchSpec ─ ModelRevision
 ├─ Factory ─ DeploymentPlan ─ LoomRun
 │   └─ WarpBubble ─ Activation ─ Completion
 └─ AuditEvent ─ EvidenceBundle ─ SupportBundle
```

### Launch Spec Catalog

一条 Launch Spec 必须绑定模型摘要、模型版本、目标设备能力、运行时和
Provider 版本、镜像或 NativePackage 摘要、引擎参数、内存预算、拓扑约束、
`InferPlan`、`BackendVariant`、`RuntimeProfile` 以及支持证据。Console 只把
Launch Spec 编译成 `DeploymentPlan`，不会生成 Docker 命令或任意 Shell。

### Placement Preview

Preview 是确定性的只读模拟。它输出候选节点、内存分解、并行拓扑、外部占用、
Data Layer 性能承诺、Loom 动态窗口、拒绝原因和证据引用。Preview 的结果有
有效期和环境 epoch，过期后必须重新计算。它不能授予资源，也不能跳过人工
审批或 Warp 的最终激活验证。

### NodeAgent 和共存

NodeAgent 通过出站安全通道注册节点、心跳、能力、占用和诊断摘要。外部
Kubernetes、Slurm 或主机进程接入 Adapter 后只形成占用事实。Loom 负责排队和
迁移策略，Warp 负责本机资源围栏和激活。任何外部系统失联时，未知占用进入
保守状态，禁止新激活，已经授权的运行按既定租约继续或安全降级。

## 4. UI 视图

Console Web UI 保持简洁的北大红主色和白色背景，采用配置优先的编辑方式。
核心页面包括集群总览、节点与加速器、模型与 Launch Spec 目录、Placement
Preview、部署与 Warp Profile、Loom Runs、Data Layer、Provider 健康、审计和
Support Bundle。模型可以通过受控接口生成结构化 PlanDraft，人工可以查看
差异、拒绝、修改、审批和回滚。拖拽图只作为计划的派生展示。

## 5. 不采纳项

- 不让 Console 取代 Loom 成为通用调度器。
- 不让 Console 直接操作 GPU 句柄、KV 队列、节点 Shell 或容器运行时 socket。
- 不把 SQLite 或内存缓存作为跨节点权威账本。SQLite 可用于本机开发读模型，
  生产审计仍使用追加事件和可验证投影。
- 不把显存估算、模型“已加载”或网关健康误当作执行完成。
- 不允许未签名的镜像、模型或 Provider 扩展进入部署目录。

## 6. 参考资料

- [GPUWorks repository](https://github.com/flitai-io/gpuworks/)
- [GPUWorks node connection](https://gpuworks.readthedocs.io/stable/en/how-to/connect-nodes/)
- [GPUWorks Kubernetes integration](https://gpuworks.readthedocs.io/stable/en/how-to/connect-kubernetes/)
- [GPUWorks CLI and package lifecycle](https://github.com/flitai-io/gpuworks/blob/master/docs-en/reference/cli.md)
